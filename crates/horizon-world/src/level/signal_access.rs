//! The shared inputs of [`super::Signals`], without a storage write or a random source.
//!
//! Horizon copy; the Bedrock harmonization is at the bottom of this
//! file (`bedrock_trapped_chest_signal` / `bedrock_jukebox_signal`):
//! the Bedrock bridge level answers
//! [`SignalAccess::block_entity_signal`] for a trapped chest from
//! the container store's viewer count through that owner, where it
//! previously inherited the trait default 0 and an open trapped
//! chest read as no signal through Horizon's evaluator. The native
//! Bedrock redstone/container paths answer the same two
//! block-entity sources through the same owners, so the cap and
//! the playing strength cannot drift between evaluators.
use super::LevelAccess;
use crate::registry::BlockStateId;
use horizon_core::{geometry::Direction, position::BlockPos};

/// The level reads and block callbacks used by the signal evaluator.
/// A shared owner implements only these reads; mutable simulations delegate their
/// existing [`LevelAccess`] through the blanket implementation below.
///
/// Every read except [`Self::block_state`] defaults to the same vanilla
/// answer [`LevelAccess`] gives (no subscribed Part, no block entity), so a
/// shared owner with no hooks or block entities overrides only what it
/// actually answers instead of restating each default — a restated default
/// that drifted (e.g. an `adjust_signal` answering 0 rather than `vanilla`)
/// would silently kill every signal through that owner.
pub trait SignalAccess {
    /// The state at `pos`, including air outside loaded storage.
    fn block_state(&self, pos: BlockPos) -> BlockStateId;
    /// The current shulker lid state used by wire support checks.
    /// `None` (the default) when no shulker box block entity lives there.
    fn shulker_is_closed(&self, _pos: BlockPos) -> Option<bool> {
        None
    }
    /// The current lid progress used by the box's collision shape.
    fn shulker_lid_progress(&self, _pos: BlockPos) -> Option<f32> {
        None
    }
    /// The block's signal-source answer after its Part.
    /// The default keeps the vanilla answer.
    fn adjust_signal_source(&self, _state: BlockStateId, vanilla: bool) -> bool {
        vanilla
    }
    /// Whether weak-power queries have a subscribed Part.
    fn has_weak_power_hook(&self) -> bool {
        false
    }
    /// The conductor answer after the block's weak-power Part.
    /// The default keeps the vanilla answer.
    fn adjust_should_check_weak_power(
        &self,
        _pos: BlockPos,
        _state: BlockStateId,
        _direction: Direction,
        vanilla: bool,
    ) -> bool {
        vanilla
    }
    /// Whether wire-connection queries have a subscribed Part.
    fn has_redstone_wire_connection_hook(&self) -> bool {
        false
    }
    /// The wire-connection answer after the block's Part.
    /// The default keeps the vanilla answer.
    fn adjust_should_redstone_wire_connect_to(
        &self,
        _pos: BlockPos,
        _state: BlockStateId,
        _direction: Option<Direction>,
        vanilla: bool,
    ) -> bool {
        vanilla
    }
    /// The weak or strong output after the block's Part.
    /// The default keeps the vanilla answer.
    fn adjust_signal(
        &self,
        _pos: BlockPos,
        _state: BlockStateId,
        _direction: Direction,
        _direct: bool,
        vanilla: i32,
    ) -> i32 {
        vanilla
    }
    /// The output of a source whose value lives in its block entity.
    /// The default is 0: no block-entity source lives in this owner.
    fn block_entity_signal(
        &self,
        _pos: BlockPos,
        _state: BlockStateId,
        _direction: Direction,
    ) -> i32 {
        0
    }
}

impl<L: LevelAccess + ?Sized> SignalAccess for L {
    fn block_state(&self, pos: BlockPos) -> BlockStateId {
        LevelAccess::block_state(self, pos)
    }
    fn shulker_is_closed(&self, pos: BlockPos) -> Option<bool> {
        LevelAccess::shulker_is_closed(self, pos)
    }
    fn shulker_lid_progress(&self, pos: BlockPos) -> Option<f32> {
        LevelAccess::shulker_lid_progress(self, pos)
    }
    fn adjust_signal_source(&self, state: BlockStateId, vanilla: bool) -> bool {
        LevelAccess::adjust_signal_source(self, state, vanilla)
    }
    fn has_weak_power_hook(&self) -> bool {
        LevelAccess::has_weak_power_hook(self)
    }
    fn adjust_should_check_weak_power(
        &self,
        pos: BlockPos,
        state: BlockStateId,
        direction: Direction,
        vanilla: bool,
    ) -> bool {
        LevelAccess::adjust_should_check_weak_power(self, pos, state, direction, vanilla)
    }
    fn has_redstone_wire_connection_hook(&self) -> bool {
        LevelAccess::has_redstone_wire_connection_hook(self)
    }
    fn adjust_should_redstone_wire_connect_to(
        &self,
        pos: BlockPos,
        state: BlockStateId,
        direction: Option<Direction>,
        vanilla: bool,
    ) -> bool {
        LevelAccess::adjust_should_redstone_wire_connect_to(self, pos, state, direction, vanilla)
    }
    fn adjust_signal(
        &self,
        pos: BlockPos,
        state: BlockStateId,
        direction: Direction,
        direct: bool,
        vanilla: i32,
    ) -> i32 {
        LevelAccess::adjust_signal(self, pos, state, direction, direct, vanilla)
    }
    fn block_entity_signal(&self, pos: BlockPos, state: BlockStateId, direction: Direction) -> i32 {
        LevelAccess::block_entity_signal(self, pos, state, direction)
    }
}

/// Bedrock harmonization of the block-entity signal a trapped chest
/// emits (`TrappedChestBlock.getSignal`/`getDirectSignal`, read through
/// [`SignalAccess::block_entity_signal`]): one strength per viewer of
/// either half, capped at the redstone maximum 15. The Bedrock server
/// keeps viewer counts in its container store, not in a block entity
/// this crate can reach, so the count crosses as plain data and this
/// is the single owner of the cap — callers must not re-clamp locally.
pub fn bedrock_trapped_chest_signal(viewers: u32) -> i32 {
    viewers.min(15) as i32
}

/// Bedrock harmonization of the block-entity signal a jukebox
/// emits while a disc is playing (`JukeboxBlock.getSignal`, read
/// through [`SignalAccess::block_entity_signal`] in Horizon's
/// evaluator): full strength 15 while playing, 0 once the track
/// ends or the disc is ejected. This is not the comparator disc
/// reading (that varies per disc and persists while the disc is
/// merely stored). Playing-ness is the Bedrock coordinator's
/// track truth and crosses as plain data; this is the single
/// owner of the strength — the native redstone source feeder
/// must not restate the literal locally.
pub fn bedrock_jukebox_signal(playing: bool) -> i32 {
    if playing { 15 } else { 0 }
}

#[cfg(test)]
mod bedrock_tests {
    use super::{bedrock_jukebox_signal, bedrock_trapped_chest_signal};

    #[test]
    fn trapped_chest_signal_is_viewers_capped_at_fifteen() {
        assert_eq!(bedrock_trapped_chest_signal(0), 0);
        assert_eq!(bedrock_trapped_chest_signal(1), 1);
        assert_eq!(bedrock_trapped_chest_signal(14), 14);
        assert_eq!(bedrock_trapped_chest_signal(15), 15);
        assert_eq!(bedrock_trapped_chest_signal(16), 15);
        assert_eq!(bedrock_trapped_chest_signal(u32::MAX), 15);
    }

    #[test]
    fn jukebox_signal_is_full_strength_only_while_playing() {
        assert_eq!(bedrock_jukebox_signal(true), 15);
        assert_eq!(bedrock_jukebox_signal(false), 0);
    }
}

#[cfg(test)]
mod default_tests {
    use super::SignalAccess;
    use crate::registry::BlockStateId;
    use horizon_core::{geometry::Direction, position::BlockPos};

    /// A shared owner with no hooks and no block entities: it answers only
    /// `block_state`, so every other read must fall back to the vanilla
    /// default `LevelAccess` gives, exactly as the blanket impl would
    /// forward it.
    struct BareLevel;

    impl SignalAccess for BareLevel {
        fn block_state(&self, _pos: BlockPos) -> BlockStateId {
            BlockStateId(0)
        }
    }

    #[test]
    fn bare_owner_defaults_keep_vanilla_answers() {
        let level = BareLevel;
        let pos = BlockPos::new(1, 64, -2);
        let state = BlockStateId(7);
        assert_eq!(level.shulker_is_closed(pos), None);
        assert_eq!(level.shulker_lid_progress(pos), None);
        assert!(level.adjust_signal_source(state, true));
        assert!(!level.adjust_signal_source(state, false));
        assert!(!level.has_weak_power_hook());
        assert!(level.adjust_should_check_weak_power(
            pos,
            state,
            Direction::Up,
            true
        ));
        assert!(!level.adjust_should_check_weak_power(
            pos,
            state,
            Direction::Up,
            false
        ));
        assert!(!level.has_redstone_wire_connection_hook());
        assert!(level.adjust_should_redstone_wire_connect_to(
            pos,
            state,
            Some(Direction::North),
            true
        ));
        assert!(!level.adjust_should_redstone_wire_connect_to(pos, state, None, false));
        // The load-bearing one: a default that answered 0 here would kill
        // every weak and strong signal read through a bare owner.
        assert_eq!(level.adjust_signal(pos, state, Direction::Up, false, 13), 13);
        assert_eq!(level.adjust_signal(pos, state, Direction::Up, true, 13), 13);
        assert_eq!(level.adjust_signal(pos, state, Direction::Up, false, 0), 0);
        assert_eq!(level.block_entity_signal(pos, state, Direction::Up), 0);
    }
}
