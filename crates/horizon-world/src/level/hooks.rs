//! `neighborChanged`, `onPlace`, `affectNeighborsAfterRemoval` and
//! `updateIndirectNeighbourShapes` for the overriding vanilla classes.
//!
//! Horizon copy (byte-identical to the Horizon source before this lane);
//! the dispatch below is untouched. Bedrock harmonization at the end of
//! the file: the sponge absorb BFS (`SpongeBlock.tryAbsorbWater`, reached
//! from both `onPlace` and `neighborChanged` above) as a plain-data
//! owner over Bedrock names/`waterlogged_bit`, sharing the one BFS core
//! with the registry-shaped `Sim` path. The native Bedrock engine has no
//! sponge arm of its own, so without this the block only absorbed while
//! the Horizon bridge was attached (prepared resources + env opt-in);
//! the plain owner is what the native neighbour update calls.
use crate::registry::BlockStateId;
use horizon_core::{geometry::Direction, position::BlockPos, random::RandomSource};
use {
    super::{
        LevelAccess, LevelEvent, Sim,
        classes::Class,
        states::BlockId,
        update::{below, rel},
    },
    horizon_core::neighbour_update::NeighbourUpdate,
};

impl<L: LevelAccess + ?Sized> Sim<'_, L> {
    /// `BlockState.handleNeighborChanged`.
    pub fn neighbor_changed(
        &mut self,
        state: BlockStateId,
        pos: BlockPos,
        changed: BlockId,
        moved: bool,
    ) {
        self.neighbor_changed_oriented(state, pos, changed, None, moved);
    }
    pub fn neighbor_changed_oriented(
        &mut self,
        state: BlockStateId,
        pos: BlockPos,
        changed: BlockId,
        orientation: Option<super::orientation::Orientation>,
        moved: bool,
    ) {
        self.level
            .observe_neighbor_changed(self.ticks, pos, state, changed, moved);
        if self.level.template_suppressed(state) {
            self.level.send_block_updated(pos);
            return;
        }
        let b = self.b;
        let block = b.block(state);
        let chain = &b.data(state).chain;
        for &class in chain.iter() {
            match class {
                Class::AbstractSkull => self.skull_neighbor_changed(pos, state),
                Class::BaseRail => self.rail_neighbor_changed(pos, state, changed, moved),
                Class::Bell => self.bell_neighbor_changed(pos, state),
                Class::BigDripleaf => {
                    if self.has_neighbor_signal(pos) {
                        self.big_dripleaf_reset_tilt(pos, state);
                    }
                }
                Class::Command => {
                    // CommandBlock.setPoweredAndUpdate
                    let signal = self.has_neighbor_signal(pos);
                    if let Some((was_powered, automatic)) =
                        self.level.set_command_block_powered(pos, signal)
                        && signal
                        && !was_powered
                        && !automatic
                        && !b.is_block(state, b.named.chain_command_block)
                    {
                        self.schedule_tick(pos, block, 1);
                    }
                }
                // StructureBlock.neighborChanged: the caller owns the block entity.
                Class::Structure => self.emit(LevelEvent::BlockEvent {
                    pos,
                    state,
                    kind: "structure_block",
                }),
                // TestBlock.neighborChanged: the caller owns the block entity.
                Class::TestBlock => self.emit(LevelEvent::BlockEvent {
                    pos,
                    state,
                    kind: "test_block",
                }),
                Class::CopperBulb => self.copper_bulb_check(pos, state),
                Class::Crafter => self.crafter_neighbor_changed(pos, state),
                Class::Diode => self.diode_neighbor_changed(pos, state),
                Class::Dispenser => self.dispenser_neighbor_changed(pos, state),
                Class::Door => self.door_neighbor_changed(pos, state, changed),
                Class::FenceGate => self.gate_neighbor_changed(pos, state),
                Class::FrostedIce => {
                    if b.block_data(changed).is(Class::FrostedIce)
                        && self.frosted_ice_fewer_neighbours_than(pos, 2)
                    {
                        self.frosted_ice_melt(pos, state);
                    }
                }
                Class::Hopper => self.hopper_check_powered(pos, state),
                Class::Liquid => self.liquid_block_changed(pos, state),
                Class::Note => self.note_neighbor_changed(pos, state),
                Class::PistonBase => self.piston_check_if_extend(pos, state),
                Class::PistonHead => {
                    if self.can_survive(state, pos) {
                        let base = rel(pos, b.facing(state).opposite());
                        self.neighbor_changed_at_oriented(
                            base,
                            changed,
                            orientation.map(|o| o.with_front(b.facing(state).opposite())),
                        );
                    }
                }
                Class::RedstoneLamp => self.lamp_neighbor_changed(pos, state),
                Class::RedstoneTorch => self.torch_neighbor_changed(pos, state),
                Class::RedstoneWire => {
                    // RedStoneWireBlock.neighborChanged: a client's wire keeps the power the
                    // server sent (#16864).
                    if self.level.is_client_side()
                        || self.level.redstone_experiments() && changed == b.named.redstone_wire
                    {
                        return;
                    }
                    if self.can_survive(state, pos) {
                        self.wire_update_power(pos, state, orientation, false);
                    } else {
                        self.drop_resources(state, pos);
                        self.remove_block(pos, false);
                    }
                }
                Class::Shelf => self.shelf_neighbor_changed(pos, state),
                Class::Sponge => self.sponge_try_absorb(pos),
                Class::Tnt => self.tnt_check(pos),
                Class::TrapDoor => self.trapdoor_neighbor_changed(pos, state),
                _ => continue,
            }
            let _ = block;
            return;
        }
    }

    /// `BlockState.onPlace`.
    pub fn on_place(&mut self, state: BlockStateId, pos: BlockPos, old: BlockStateId, moved: bool) {
        // A TNT template would prime where a piston lands it, a rail's would reshape.
        if self.level.template_suppressed(state) {
            return;
        }
        let b = self.b;
        // A mod block's part runs first, as a Java `onPlace` override does before or instead of
        // its `super` call.
        let placed = b.block(state);
        let (mut state, mut handled) = (state, false);
        self.level
            .before_on_place(self.ticks, pos, &mut state, old, moved, &mut handled);
        if handled || b.block(state) != placed {
            return;
        }
        let block = b.block(state);
        let same = b.block(old) == block;
        if !same
            && !b.data(state).is(Class::CarvedPumpkin)
            && self
                .level
                .golem_heads()
                .is_some_and(|heads| b.in_set(state, heads))
        {
            self.emit(LevelEvent::BlockEvent {
                pos,
                state,
                kind: "golem",
            });
        }
        let chain = &b.data(state).chain;
        for &class in chain.iter() {
            match class {
                Class::Fire => {
                    self.base_fire_on_place(pos, state, same);
                    let delay = 30 + self.random().next_int_bound(10).unwrap_or(0);
                    self.schedule_tick(pos, block, delay);
                }
                Class::BaseFire => self.base_fire_on_place(pos, state, same),
                Class::DetectorRail | Class::BaseRail => {
                    if !same {
                        let updated = self.rail_update_state(pos, state, moved);
                        if class == Class::DetectorRail {
                            self.detector_rail_check_pressed(pos, updated);
                        }
                    }
                }
                Class::Brushable => {
                    self.schedule_tick(pos, block, 2);
                }
                Class::Composter => {
                    if b.table.int(state, b.props.level) == 7 {
                        self.schedule_tick(pos, block, 20);
                    }
                }
                Class::CopperBulb => {
                    if !same {
                        self.copper_bulb_check(pos, state);
                    }
                }
                Class::CoralFan | Class::CoralPlant | Class::CoralWallFan => {
                    self.coral_try_schedule_die_tick(state, pos)
                }
                Class::Diode => self.diode_update_neighbors_in_front(pos, state),
                Class::FallingBlock => {
                    let delay = if b.data(state).is(Class::DragonEgg) {
                        5
                    } else {
                        2
                    };
                    self.schedule_tick(pos, block, delay);
                }
                Class::Frogspawn => {
                    let delay = self
                        .random()
                        .next_int_between_inclusive(3600, 12000)
                        .unwrap_or(3600);
                    self.schedule_tick(pos, block, delay);
                }
                Class::FrostedIce => {
                    let delay = self
                        .random()
                        .next_int_between_inclusive(60, 120)
                        .unwrap_or(60);
                    self.schedule_tick(pos, block, delay);
                }
                Class::Hopper => {
                    if !same {
                        self.hopper_check_powered(pos, state);
                    }
                }
                Class::LightningRod => {
                    if !same
                        && b.table.bool(state, b.props.powered)
                        && !self.ticks.has_block_tick(pos, block)
                    {
                        self.schedule_tick(pos, block, 8);
                    }
                }
                Class::Liquid => self.liquid_block_changed(pos, state),
                Class::PistonBase => {
                    if !same && self.moving_piston(pos).is_none() {
                        self.piston_check_if_extend(pos, state);
                    }
                }
                Class::PotentSulfur => self.potent_sulfur_on_place(pos, state),
                Class::Observer => {
                    if !same
                        && b.table.bool(state, b.props.powered)
                        && !self.ticks.has_block_tick(pos, block)
                    {
                        let next = b.table.set_bool(state, b.props.powered, false);
                        self.set_block(pos, next, 18);
                        self.observer_update_in_front(pos, next);
                    }
                }
                Class::RedstoneTorch => self.torch_notify_neighbors(pos, state),
                Class::RedstoneWire => {
                    if !same && !self.level.is_client_side() {
                        self.wire_update_power(pos, state, None, true);
                        for direction in [Direction::Up, Direction::Down] {
                            self.update_neighbors_at(rel(pos, direction), block);
                        }
                        self.wire_update_neighbors_of_neighboring_wires(pos);
                    }
                }
                Class::Scaffolding => {
                    self.schedule_tick(pos, block, 1);
                }
                Class::Shelf => self.shelf_on_place(pos, state, old),
                // CarvedPumpkinBlock.onPlace: a pumpkin placed by any means may
                // complete a golem; the caller builds it.
                Class::CarvedPumpkin if !same => self.emit(LevelEvent::BlockEvent {
                    pos,
                    state,
                    kind: "golem",
                }),
                // SnifferEggBlock.onPlace; `hatchBoost` tests the block below
                // against `#sniffer_egg_hatch_boost`, which data packs may change.
                Class::SnifferEgg => {
                    let boosted =
                        b.in_world_tag(self.below_state(pos), "minecraft:sniffer_egg_hatch_boost");
                    if boosted {
                        self.level_event(3009, pos, 0);
                    }
                    self.game_event_state(pos, "minecraft:block_place", state);
                    let delay = if boosted { 12000 } else { 24000 } / 3;
                    let jitter = self.random().next_int_bound(300).unwrap_or(0);
                    self.schedule_tick(pos, block, delay + jitter);
                }
                Class::SculkSensor => {
                    if !same
                        && b.table.int(state, b.props.power) > 0
                        && !self.ticks.has_block_tick(pos, block)
                    {
                        self.set_block(pos, b.table.set_int(state, b.props.power, 0), 18);
                    }
                }
                Class::Sponge => {
                    if !same {
                        self.sponge_try_absorb(pos);
                    }
                }
                Class::WetSponge => {
                    if self.level.dimension_type().water_evaporates {
                        self.set_block_and_update(pos, b.default_of(b.named.sponge));
                        self.level_event(2009, pos, 0);
                        let pitch = (1.0 + self.random().next_float() * 0.2) * 0.7;
                        self.emit(super::LevelEvent::Sound {
                            pos,
                            sound: "minecraft:block.wet_sponge.dries".into(),
                            volume: 1.0,
                            pitch,
                        });
                    }
                }
                Class::Target => {
                    if !same
                        && b.table.int(state, b.props.power) > 0
                        && !self.ticks.has_block_tick(pos, block)
                    {
                        self.set_block(pos, b.table.set_int(state, b.props.power, 0), 18);
                    }
                }
                Class::Tnt => {
                    if !same {
                        self.tnt_check(pos);
                    }
                }
                Class::TripWire => {
                    if !same {
                        self.tripwire_update_source(pos, state);
                    }
                }
                Class::TurtleEgg => {
                    if b.in_set(self.below_state(pos), &b.tags.sand) {
                        self.level_event(2012, pos, 15);
                    }
                }
                _ => continue,
            }
            return;
        }
    }

    /// `BlockState.affectNeighborsAfterRemoval`: the block's own class first, as an override's
    /// `super` call, then the updates a mod's part asked for, in the order it asked.
    /// Vanilla takes a `ServerLevel`, so client-side levels skip it.
    pub fn affect_neighbors_after_removal(
        &mut self,
        state: BlockStateId,
        pos: BlockPos,
        moved: bool,
    ) {
        if self.level.is_client_side() {
            return;
        }
        self.class_affect_neighbors_after_removal(state, pos, moved);
        let mut updates = Vec::new();
        self.level
            .affect_neighbors_after_removal(pos, state, moved, &mut updates);
        let block = self.b.block(state);
        for update in updates {
            self.neighbour_update(pos, block, update);
        }
    }

    /// One `NeighbourUpdate` from `pos`, `block` being the block vanilla passes as the one that
    /// changed there.
    pub fn neighbour_update(&mut self, pos: BlockPos, block: BlockId, update: NeighbourUpdate) {
        match update {
            NeighbourUpdate::OutputSignal => self.update_neighbour_for_output_signal(pos, block),
            NeighbourUpdate::Neighbours => self.update_neighbors_at(pos, block),
            NeighbourUpdate::NeighboursExcept(skip) => {
                self.update_neighbors_at_except(pos, block, skip)
            }
        }
    }

    fn class_affect_neighbors_after_removal(
        &mut self,
        state: BlockStateId,
        pos: BlockPos,
        moved: bool,
    ) {
        let b = self.b;
        let block = b.block(state);
        let chain = &b.data(state).chain;
        for &class in chain.iter() {
            match class {
                Class::AbstractFurnace
                | Class::Barrel
                | Class::BrewingStand
                | Class::Chest
                | Class::ChiseledBookShelf
                | Class::Crafter
                | Class::CreakingHeart
                | Class::DecoratedPot
                | Class::Dispenser
                | Class::Hopper
                | Class::Jukebox
                | Class::ShulkerBox
                | Class::CopperGolemStatue => self.update_neighbour_for_output_signal(pos, block),
                Class::Shelf => {
                    self.update_neighbour_for_output_signal(pos, block);
                    self.shelf_after_powering_down(pos, state);
                }
                Class::BasePressurePlate => {
                    if !moved && self.plate_signal_for_state(state) > 0 {
                        self.plate_update_neighbours(pos, block);
                    }
                }
                Class::BaseRail => {
                    if !moved {
                        if self.rail_shape(state).starts_with("ascending") {
                            self.update_neighbors_at(super::update::above(pos), block);
                        }
                        if !b.data(state).is(Class::Rail) {
                            self.update_neighbors_at(pos, block);
                            self.update_neighbors_at(below(pos), block);
                        }
                    }
                }
                Class::Button | Class::Lever => {
                    if !moved && b.table.bool(state, b.props.powered) {
                        self.attached_update_neighbours(pos, state);
                    }
                }
                Class::LightningRod => {
                    if b.table.bool(state, b.props.powered) {
                        self.lightning_rod_update_neighbors(pos, state);
                    }
                }
                Class::PistonHead => {
                    let base_pos = rel(pos, b.facing(state).opposite());
                    let base = self.state(base_pos);
                    if self.piston_head_fitting_base(state, base) {
                        self.destroy_block(base_pos, true, super::flags::UPDATE_LIMIT);
                    }
                }
                Class::Lectern => {
                    if b.table.bool(state, b.props.powered) {
                        self.lectern_update_below(pos, state);
                    }
                }
                Class::Diode => {
                    if !moved {
                        self.diode_update_neighbors_in_front(pos, state);
                    }
                }
                Class::Observer => {
                    if b.table.bool(state, b.props.powered) && self.ticks.has_block_tick(pos, block)
                    {
                        let off = b.table.set_bool(state, b.props.powered, false);
                        self.observer_update_in_front(pos, off);
                    }
                }
                Class::RedstoneTorch => {
                    if !moved {
                        self.torch_notify_neighbors(pos, state);
                    }
                }
                Class::RedstoneWire => {
                    if !moved {
                        for direction in Direction::ALL {
                            self.update_neighbors_at(rel(pos, direction), block);
                        }
                        self.wire_update_power(pos, state, None, false);
                        self.wire_update_neighbors_of_neighboring_wires(pos);
                    }
                }
                Class::SculkSensor => {
                    if b.table.text(state, b.table_phase_key()) == "active" {
                        self.update_neighbors_at(pos, block);
                        self.update_neighbors_at(below(pos), block);
                    }
                }
                Class::TripWire => {
                    if !moved {
                        let powered = b.table.set_bool(state, b.props.powered, true);
                        self.tripwire_update_source(pos, powered);
                    }
                }
                Class::TripWireHook => {
                    if !moved {
                        self.tripwire_hook_removed(pos, state);
                    }
                }
                _ => continue,
            }
            return;
        }
    }

    /// `BlockState.updateIndirectNeighbourShapes` (only redstone wire overrides it).
    pub fn update_indirect_neighbour_shapes(
        &mut self,
        state: BlockStateId,
        pos: BlockPos,
        flags: i32,
        limit: i32,
    ) {
        if self.b.is_block(state, self.b.named.redstone_wire) {
            self.wire_update_indirect(state, pos, flags, limit);
        }
    }

    /// `ServerPlayerGameMode.destroyBlock`: `playerWillDestroy` then
    /// `removeBlock`. Drops are the caller's (tool-dependent loot).
    pub(crate) fn player_destroy(
        &mut self,
        pos: BlockPos,
        creative: bool,
        correct_tool: bool,
        source: Option<super::LevelEventPlayer>,
    ) -> bool {
        let b = self.b;
        let p = b.props;
        let state = self.state(pos);
        if b.is_air(state) {
            return false;
        }
        let data = b.data(state);
        // DoorBlock also clears the bottom half when the tool would not drop it.
        if ((creative && data.is(Class::DoublePlant))
            || (data.is(Class::Door) && (creative || !correct_tool)))
            && b.table.text(state, p.half) == "upper"
        {
            let bottom = below(pos);
            let bottom_state = self.state(bottom);
            if b.is_block(bottom_state, b.block(state))
                && b.table.text(bottom_state, p.half) == "lower"
            {
                let replacement = if b.is_water_fluid(b.fluid(bottom_state).kind()) {
                    b.default_of(b.named.water)
                } else {
                    b.air()
                };
                self.set_block(bottom, replacement, 35);
                self.level_event_from(source, 2001, bottom, bottom_state.0 as i32);
            }
        }
        if creative && data.is(Class::AbstractBed) && b.table.text(state, p.part) == "foot" {
            let head_pos = rel(pos, b.facing(state));
            let head = self.state(head_pos);
            if b.is_block(head, b.block(state)) && b.table.text(head, p.part) == "head" {
                self.set_block(head_pos, b.air(), 35);
                self.level_event_from(source, 2001, head_pos, head.0 as i32);
            }
        }
        // PistonHeadBlock.playerWillDestroy: in creative, destroy the base piston
        // without drops so removing the head does not drop a piston item.
        if creative && data.is(Class::PistonHead) {
            let base_pos = rel(pos, b.facing(state).opposite());
            let base = self.state(base_pos);
            if self.piston_head_fitting_base(state, base) {
                self.destroy_block(base_pos, false, super::flags::UPDATE_LIMIT);
            }
        }
        // TntBlock.playerWillDestroy: unstable TNT primes unless instabuild.
        // The block goes below whether or not the prime lit a fuse.
        if !creative && data.is(Class::Tnt) && b.table.bool(state, p.unstable) {
            self.prime_tnt(pos);
        }
        // BaseFireBlock emits extinguish and suppresses generic destroy particles/sound.
        if data.is(Class::BaseFire) {
            self.level_event(1009, pos, 0);
        } else {
            self.level_event_from(source, 2001, pos, state.0 as i32);
        }
        self.game_event(pos, "minecraft:block_destroy");
        let removed = self.remove_block(pos, false);
        // MovingPistonBlock.destroy: a moving piston the player broke takes
        // the extended base behind it with it. setBlock callers keep it.
        if removed && b.is_block(state, b.named.moving_piston) {
            self.destroy_moving_piston_base(pos, state);
        }
        removed
    }
    /// `TurtleEggBlock.playerDestroy` (after the drops): `decreaseEggs` plays the
    /// break and puts back all but one egg of the mined stack. `destroyed` is the
    /// state that was broken.
    pub(crate) fn turtle_egg_destroyed_by_player(
        &mut self,
        pos: BlockPos,
        destroyed: BlockStateId,
    ) {
        let b = self.b;
        if !b.data(destroyed).is(Class::TurtleEgg) {
            return;
        }
        let pitch = 0.9 + self.random().next_float() * 0.2;
        self.sound(
            pos,
            &std::sync::Arc::from("minecraft:entity.turtle.egg_break"),
            0.7,
            pitch,
        );
        let eggs = b.table.int(destroyed, b.props.eggs);
        if eggs > 1 {
            self.set_block(pos, b.table.set_int(destroyed, b.props.eggs, eggs - 1), 2);
            self.game_event(pos, "minecraft:block_destroy");
            self.level_event(2001, pos, destroyed.0 as i32);
        }
    }
    /// `IceBlock.playerDestroy` (after the drops): mined ice turns into water
    /// when it sits over a solid block or a liquid, unless the tool prevents
    /// ice melting (silk touch). In the nether, where water evaporates, the
    /// block stays air.
    pub(crate) fn ice_destroyed_by_player(
        &mut self,
        pos: BlockPos,
        destroyed: BlockStateId,
        prevents_melting: bool,
    ) {
        let b = self.b;
        if !b.data(destroyed).is(Class::Ice)
            || prevents_melting
            || self.level.dimension_type().water_evaporates
        {
            return;
        }
        let below = self.below_state(pos);
        if b.in_set(below, &b.tags.blocks_motion) || b.liquid(below) {
            let water = b.default_of(b.named.water);
            self.set_block_and_update(pos, water);
        }
    }
    /// `entityInside` for entity-sensing blocks.
    pub(crate) fn entity_inside(&mut self, pos: BlockPos) {
        let b = self.b;
        let state = self.state(pos);
        if self.level.template_suppressed(state) {
            return;
        }
        let data = b.data(state);
        if data.is(Class::BasePressurePlate) {
            let signal = self.plate_signal_for_state(state);
            if signal == 0 {
                self.plate_check_pressed(pos, state, signal);
            }
        } else if data.is(Class::DetectorRail) {
            if !b.table.bool(state, b.props.powered) {
                self.detector_rail_check_pressed(pos, state);
            }
        } else if data.is(Class::Button) {
            // ButtonBlock.entityInside: a wooden button an arrow is inside.
            if data.set_type.as_ref().is_some_and(|s| s.arrows)
                && !b.table.bool(state, b.props.powered)
            {
                self.button_check_pressed(pos, state);
            }
        } else if data.is(Class::TripWire)
            && !b.table.bool(state, b.props.powered)
            && !self.ticks.has_block_tick(pos, b.block(state))
        {
            self.tripwire_check_pressed(pos);
        }
    }

    /// `LilyPadBlock.entityInside` for a boat: the lily pad at `pos` is
    /// destroyed with its drops (`Level.destroyBlock(pos, true, entity)`).
    pub(crate) fn boat_inside(&mut self, pos: BlockPos) {
        let b = self.b;
        let state = self.state(pos);
        if b.data(state).is(Class::LilyPad) && !self.level.template_suppressed(state) {
            self.destroy_block(pos, true, super::flags::UPDATE_LIMIT);
        }
    }

    // ---- misc helpers ----

    /// `BaseFireBlock.onPlace`: a fire inside an empty obsidian frame (in the
    /// overworld or the nether) lights it, otherwise one that cannot survive
    /// goes out.
    fn base_fire_on_place(&mut self, pos: BlockPos, state: BlockStateId, same: bool) {
        if same {
            return;
        }
        if matches!(
            self.level.level_key(),
            super::LevelKey::OVERWORLD | super::LevelKey::NETHER
        ) && let Some(shape) = self.find_empty_portal_shape(pos, true)
            && self.level.allow_portal_spawn(pos, state, &shape)
        {
            self.create_portal_blocks(&shape);
            return;
        }
        if !self.can_survive(state, pos) {
            self.remove_block(pos, false);
        }
    }
    /// `SpongeBlock.tryAbsorbWater`.
    pub(crate) fn sponge_try_absorb(&mut self, start: BlockPos) {
        if self.sponge_remove_water(start) {
            let b = self.b;
            self.set_block(start, b.default_of(b.named.wet_sponge), 2);
            self.level.observe_sponge_absorb(start);
            self.emit(super::LevelEvent::Sound {
                pos: start,
                sound: "minecraft:block.sponge.absorb".into(),
                volume: 1.0,
                pitch: 1.0,
            });
        }
    }
    fn sponge_remove_water(&mut self, start: BlockPos) -> bool {
        let b = self.b;
        sponge_bfs(start, &mut |pos| {
            let state = self.state(pos);
            if !b.is_water_fluid(self.fluid_at(pos).kind()) {
                false
            } else if self.pickup_block(pos, state, false) {
                true
            } else if b.instance_of(state, Class::Liquid) {
                self.set_block_and_update(pos, b.air());
                true
            } else {
                let n = b.named;
                let block = b.block(state);
                if block != n.kelp
                    && block != n.kelp_plant
                    && block != n.seagrass
                    && block != n.tall_seagrass
                {
                    return false;
                }
                self.drop_resources(state, pos);
                self.set_block_and_update(pos, b.air());
                true
            }
        })
    }
    fn frosted_ice_fewer_neighbours_than(&self, pos: BlockPos, limit: i32) -> bool {
        let mut count = 0;
        for direction in Direction::ALL {
            if self
                .b
                .data(self.rel_state(pos, direction))
                .is(Class::FrostedIce)
            {
                count += 1;
                if count >= limit {
                    return false;
                }
            }
        }
        true
    }
    /// `FrostedIceBlock.melt` → `IceBlock.melt`.
    pub(crate) fn frosted_ice_melt(&mut self, pos: BlockPos, state: BlockStateId) {
        self.ice_melt(pos, state);
    }
    /// `IceBlock.melt`.
    pub(crate) fn ice_melt(&mut self, pos: BlockPos, state: BlockStateId) {
        let b = self.b;
        let target = if self.level.dimension_type().water_evaporates {
            b.air()
        } else {
            b.default_of(b.named.water)
        };
        if !self.level.allow_block_fade(pos, state, target) {
            return;
        }
        if self.level.dimension_type().water_evaporates {
            self.remove_block(pos, false);
        } else {
            self.set_block_and_update(pos, target);
            self.neighbor_changed_at(pos, b.named.water);
            self.game_event_state(pos, "minecraft:block_destroy", state);
        }
    }
    /// `BigDripleafBlock.entityInside` on a server level: an entity standing on
    /// a flat leaf (`canEntityTilt`: on the ground, its feet above the leaf's
    /// lowest top, 11/16, less 4/16: 0.6875) tilts it UNSTABLE unless the leaf
    /// is powered; `setTiltAndScheduleTick` with no sound (UNSTABLE causes no
    /// vibration) and the next state in 10 ticks.
    pub(crate) fn big_dripleaf_entity_inside(
        &mut self,
        pos: BlockPos,
        on_ground: bool,
        feet_y: f64,
    ) {
        let b = self.b;
        let state = self.state(pos);
        if !b.data(state).is(Class::BigDripleaf)
            || self.level.template_suppressed(state)
            || b.table.text(state, b.props.tilt) != "none"
            || !(on_ground && feet_y > f64::from(pos.y) + f64::from(0.6875_f32))
            || self.has_neighbor_signal(pos)
        {
            return;
        }
        self.set_block(pos, b.table.set_text(state, b.props.tilt, "unstable"), 2);
        self.schedule_tick(pos, b.block(state), 10);
    }
    /// `BigDripleafBlock.onProjectileHit`: FULL immediately, even while
    /// powered; setTiltAndScheduleTick plays the down sound and resets in 100.
    pub(crate) fn big_dripleaf_projectile_hit(&mut self, pos: BlockPos) -> bool {
        let b = self.b;
        let state = self.state(pos);
        if !b.data(state).is(Class::BigDripleaf) {
            return false;
        }
        let next = b.table.set_text(state, b.props.tilt, "full");
        self.set_block(pos, next, 2);
        if state != next {
            self.game_event(pos, "minecraft:block_change");
        }
        let pitch = self.random().next_float() * 0.4 + 0.8;
        self.emit(LevelEvent::Sound {
            pos,
            sound: "minecraft:block.big_dripleaf.tilt_down".into(),
            volume: 1.0,
            pitch,
        });
        self.schedule_tick(pos, b.block(state), 100);
        true
    }
    /// `BigDripleafBlock.resetTilt`.
    pub(crate) fn big_dripleaf_reset_tilt(&mut self, pos: BlockPos, state: BlockStateId) {
        let b = self.b;
        let next = b.table.set_text(state, b.props.tilt, "none");
        self.set_block(pos, next, 2);
        if b.table.text(state, b.props.tilt) != "none" {
            // setTilt: NONE causes a vibration when the tilt changes.
            self.game_event(pos, "minecraft:block_change");
            let pitch = self.random().next_float() * 0.4 + 0.8;
            self.emit(super::LevelEvent::Sound {
                pos,
                sound: "minecraft:block.big_dripleaf.tilt_up".into(),
                volume: 1.0,
                pitch,
            });
        }
    }
}

impl super::Behaviours {
    pub(crate) fn table_phase_key(&self) -> super::states::PropKey {
        self.props.sculk_sensor_phase
    }
}

/// The one `SpongeBlock.removeWaterBFS` walk: breadth-first from the
/// sponge in `Direction::ALL` order, depth at most 6, stopping as soon
/// as 65 cells (the sponge plus 64 absorbed) have been accepted.
/// `accept` is asked once per visited non-sponge cell, in walk order,
/// and performs that cell's removal itself (the registry path above
/// interleaves its writes with the walk, as vanilla does); only
/// accepted cells expand. Returns whether anything was absorbed.
fn sponge_bfs(start: BlockPos, accept: &mut impl FnMut(BlockPos) -> bool) -> bool {
    use std::collections::{HashSet, VecDeque};
    let mut queue = VecDeque::from([(start, 0)]);
    let mut visited = HashSet::new();
    let mut count = 0;
    while let Some((pos, depth)) = queue.pop_front() {
        if !visited.insert(pos) {
            continue;
        }
        if pos != start && !accept(pos) {
            continue;
        }
        count += 1;
        if count >= 65 {
            return count > 1;
        }
        if depth < 6 {
            for direction in Direction::ALL {
                queue.push_back((rel(pos, direction), depth + 1));
            }
        }
    }
    count > 1
}

/// What one cell is to a sponge, in Bedrock terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BedrockSpongeCell {
    /// No water here (including a bubble column, whose water vanilla
    /// does not absorb: it is neither a liquid block, bucket-pickup,
    /// nor one of the named plants).
    Dry,
    /// `water`/`flowing_water` at any `liquid_depth`: removed.
    Water,
    /// Kelp/seagrass in water: removed with its drops.
    Plant,
    /// A waterlogged block: the block stays, its water is drained
    /// (vanilla `BucketPickup` on a `SimpleWaterlogged` block).
    Waterlogged,
}

/// Classify a Bedrock cell for [`bedrock_sponge_absorb`]. Water and
/// plant names must be bare or `minecraft:`-namespaced (a foreign
/// `mod:water` is not guessed vanilla); a `[state=...]` suffix does
/// not change the block (the same caller-supplied spelling the fluid
/// classifiers accept, e.g. `minecraft:water[liquid_depth=0]`), but
/// an embedded `waterlogged=true`/`waterlogged_bit=1` in that suffix
/// counts even when the flag argument is its `false` default — the
/// two cannot be told apart, so the string is never contradicted by
/// omission, and an embedded `false`/`0` never cancels the flag. A
/// malformed suffix (no closing `]`, trailing junk) states nothing.
/// The waterlogged flag is taken as given, whatever the block —
/// except a bubble column, whose water vanilla never absorbs even
/// if a corrupt/synthetic `waterlogged_bit` rides on the cell:
/// draining it would also let the BFS expand through the column.
pub fn bedrock_sponge_cell(name: &str, waterlogged: bool) -> BedrockSpongeCell {
    let (name, embedded_wet) = match name.find('[') {
        Some(open) => {
            let embedded_wet =
                name[open + 1..]
                    .strip_suffix(']')
                    .is_some_and(|props| {
                        props.split(',').any(|pair| {
                            matches!(
                                pair.split_once('='),
                                Some((key, value))
                                    if matches!(
                                        key.trim(),
                                        "waterlogged" | "waterlogged_bit"
                                    ) && (value.trim() == "1"
                                        || value.trim().eq_ignore_ascii_case("true"))
                            )
                        })
                    });
            (&name[..open], embedded_wet)
        }
        None => (name, false),
    };
    let waterlogged = waterlogged || embedded_wet;
    let short = match name.split_once(':') {
        Some(("minecraft", rest)) => rest,
        Some(_) => "",
        None => name,
    };
    match short {
        "water" | "flowing_water" => BedrockSpongeCell::Water,
        "kelp" | "kelp_plant" | "seagrass" | "tall_seagrass" => BedrockSpongeCell::Plant,
        "bubble_column" => BedrockSpongeCell::Dry,
        _ if waterlogged => BedrockSpongeCell::Waterlogged,
        _ => BedrockSpongeCell::Dry,
    }
}

/// One absorbed cell and what the caller must do to it, in BFS order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BedrockSpongeAction {
    /// Set the cell to air.
    RemoveWater,
    /// Set the cell to air and drop the plant that was there.
    DropPlant,
    /// Keep the block, clear its `waterlogged_bit`.
    DrainWaterlogged,
}

/// `SpongeBlock.tryAbsorbWater` over plain Bedrock cells: the plan the
/// native neighbour update applies when a dry sponge is placed or a
/// neighbour changes. Empty means nothing absorbed and the sponge
/// stays dry; otherwise the caller applies each action, turns the
/// sponge into `wet_sponge`, and plays the absorb sound. The plan is
/// computed against the cells as classified up front; removals are
/// then applied in walk order (fluid reflow is the fluid tick's job,
/// as it is after the interleaved registry walk).
pub fn bedrock_sponge_absorb(
    start: BlockPos,
    classify: impl Fn(BlockPos) -> BedrockSpongeCell,
) -> Vec<(BlockPos, BedrockSpongeAction)> {
    let mut plan = Vec::new();
    sponge_bfs(start, &mut |pos| {
        let action = match classify(pos) {
            BedrockSpongeCell::Dry => return false,
            BedrockSpongeCell::Water => BedrockSpongeAction::RemoveWater,
            BedrockSpongeCell::Plant => BedrockSpongeAction::DropPlant,
            BedrockSpongeCell::Waterlogged => BedrockSpongeAction::DrainWaterlogged,
        };
        plan.push((pos, action));
        true
    });
    plan
}

#[cfg(test)]
mod bedrock_sponge_tests {
    use super::{
        BedrockSpongeAction, BedrockSpongeCell, bedrock_sponge_absorb, bedrock_sponge_cell,
    };
    use horizon_core::position::BlockPos;
    use std::collections::HashSet;

    fn absorb(
        wet: &[(i32, i32, i32)],
    ) -> Vec<(BlockPos, BedrockSpongeAction)> {
        let wet: HashSet<_> = wet.iter().copied().collect();
        bedrock_sponge_absorb(BlockPos::new(0, 64, 0), |pos| {
            if wet.contains(&(pos.x, pos.y, pos.z)) {
                BedrockSpongeCell::Water
            } else {
                BedrockSpongeCell::Dry
            }
        })
    }

    #[test]
    fn dry_sponge_absorbs_nothing_and_a_dry_cell_blocks_the_walk() {
        assert!(absorb(&[]).is_empty());
        // Water two cells east with a dry cell between is unreachable.
        assert!(absorb(&[(2, 64, 0)]).is_empty());
        let plan = absorb(&[(1, 64, 0), (2, 64, 0)]);
        assert_eq!(
            plan,
            [
                (BlockPos::new(1, 64, 0), BedrockSpongeAction::RemoveWater),
                (BlockPos::new(2, 64, 0), BedrockSpongeAction::RemoveWater),
            ]
        );
    }

    #[test]
    fn walk_stops_at_depth_six_and_sixty_four_cells() {
        // A straight water line east: depths 1..=6 only.
        let line: Vec<_> = (1..=10).map(|x| (x, 64, 0)).collect();
        assert_eq!(absorb(&line).len(), 6);
        // A solid water cube around the sponge: the 64-cell cap binds
        // before the depth limit does.
        let mut cube = Vec::new();
        for x in -3..=3 {
            for y in 61..=67 {
                for z in -3..=3 {
                    if (x, y, z) != (0, 64, 0) {
                        cube.push((x, y, z));
                    }
                }
            }
        }
        assert_eq!(absorb(&cube).len(), 64);
    }

    #[test]
    fn plants_drop_and_waterlogged_blocks_drain() {
        let plan = bedrock_sponge_absorb(BlockPos::new(0, 64, 0), |pos| {
            match (pos.x, pos.y, pos.z) {
                (1, 64, 0) => BedrockSpongeCell::Plant,
                (2, 64, 0) => BedrockSpongeCell::Waterlogged,
                _ => BedrockSpongeCell::Dry,
            }
        });
        assert_eq!(
            plan,
            [
                (BlockPos::new(1, 64, 0), BedrockSpongeAction::DropPlant),
                (
                    BlockPos::new(2, 64, 0),
                    BedrockSpongeAction::DrainWaterlogged
                ),
            ]
        );
    }

    #[test]
    fn bedrock_names_classify_without_guessing_foreign_blocks() {
        use BedrockSpongeCell::*;
        assert_eq!(bedrock_sponge_cell("minecraft:water", false), Water);
        assert_eq!(bedrock_sponge_cell("flowing_water", false), Water);
        assert_eq!(bedrock_sponge_cell("minecraft:kelp", true), Plant);
        assert_eq!(bedrock_sponge_cell("seagrass", false), Plant);
        // A bubble column's water is not absorbed, even with a
        // corrupt/synthetic waterlogged flag on the cell.
        assert_eq!(bedrock_sponge_cell("minecraft:bubble_column", false), Dry);
        assert_eq!(bedrock_sponge_cell("minecraft:bubble_column", true), Dry);
        // A `[state=...]` suffix does not change the block.
        assert_eq!(
            bedrock_sponge_cell("minecraft:water[liquid_depth=0]", false),
            Water
        );
        assert_eq!(
            bedrock_sponge_cell("minecraft:kelp[kelp_age=3]", false),
            Plant
        );
        assert_eq!(
            bedrock_sponge_cell("minecraft:bubble_column[drag_down=1]", true),
            Dry
        );
        assert_eq!(bedrock_sponge_cell("mod:water[liquid_depth=0]", false), Dry);
        assert_eq!(bedrock_sponge_cell("minecraft:oak_stairs", true), Waterlogged);
        assert_eq!(bedrock_sponge_cell("minecraft:oak_stairs", false), Dry);
        assert_eq!(bedrock_sponge_cell("mod:water", false), Dry);
        assert_eq!(bedrock_sponge_cell("mod:stairs", true), Waterlogged);
    }

    #[test]
    fn embedded_waterlogged_state_counts_without_the_flag() {
        use BedrockSpongeCell::*;
        // Bedrock storage embeds state in the name; a wet cell spelled
        // that way must drain even when the caller passes the flag's
        // `false` default, in either spelling and among other props.
        assert_eq!(
            bedrock_sponge_cell("minecraft:oak_stairs[waterlogged_bit=1]", false),
            Waterlogged
        );
        assert_eq!(
            bedrock_sponge_cell("minecraft:oak_slab[waterlogged=true]", false),
            Waterlogged
        );
        assert_eq!(
            bedrock_sponge_cell(
                "minecraft:oak_stairs[facing=north,waterlogged_bit=1]",
                false
            ),
            Waterlogged
        );
        // An embedded dry value states nothing and never cancels the
        // caller's flag; a malformed suffix states nothing either.
        assert_eq!(
            bedrock_sponge_cell("minecraft:oak_stairs[waterlogged_bit=0]", false),
            Dry
        );
        assert_eq!(
            bedrock_sponge_cell("minecraft:oak_stairs[waterlogged=false]", true),
            Waterlogged
        );
        assert_eq!(
            bedrock_sponge_cell("minecraft:oak_stairs[waterlogged_bit=1", false),
            Dry
        );
        assert_eq!(
            bedrock_sponge_cell("minecraft:oak_stairs[waterlogged_bit=1]extra", false),
            Dry
        );
        // The bubble-column exception covers the embedded spelling too.
        assert_eq!(
            bedrock_sponge_cell("minecraft:bubble_column[waterlogged_bit=1]", false),
            Dry
        );
    }
}
