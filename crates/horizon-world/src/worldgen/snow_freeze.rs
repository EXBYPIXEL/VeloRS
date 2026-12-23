//! Freeze exposed water and place snow across a 16-by-16 feature footprint.
use super::{
    DecodeError,
    block_feature::FeatureBlockBindings,
    feature::FeatureWorld,
    placement::{PlacementContext, PlacementQueryError},
};
use crate::{heightmap::HeightmapType, registry::BlockStateId};
#[derive(Clone, Debug)]
pub struct SnowAndFreezeFeature {
    ice: BlockStateId,
    snow: BlockStateId,
    /// Non-identity `snowy=false -> snowy=true` conversions. The
    /// pinned registry yields exactly three (grass, podzol,
    /// mycelium), so a fixed inline array scanned linearly beats a
    /// `BTreeMap` node chase on every snow column, and cloning the
    /// feature copies 24 bytes instead of bumping an `Arc` refcount.
    snowy: [(BlockStateId, BlockStateId); 3],
}
#[derive(Debug)]
pub enum SnowAndFreezeError<E> {
    World(E),
    Query(PlacementQueryError),
}
impl<E: std::fmt::Display> std::fmt::Display for SnowAndFreezeError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::World(e) => e.fmt(f),
            Self::Query(e) => e.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for SnowAndFreezeError<E> {}
/// Record one `snowy=false -> snowy=true` conversion in the fixed
/// table, dropping identity entries (they would rewrite the same
/// state) and duplicate sources (the first conversion wins; a
/// repeated source state deterministically resolves to the same
/// target anyway). A fourth distinct source means the registry no
/// longer matches the pinned three-block shape, so it is refused
/// instead of silently dropping a conversion.
fn push_snowy(
    snowy: &mut [(BlockStateId, BlockStateId); 3],
    len: &mut usize,
    from: BlockStateId,
    to: BlockStateId,
) -> Result<(), DecodeError> {
    if from == to || snowy[..*len].iter().any(|(existing, _)| *existing == from) {
        return Ok(());
    }
    if *len == snowy.len() {
        return Err(DecodeError::Field("snowy conversions"));
    }
    snowy[*len] = (from, to);
    *len += 1;
    Ok(())
}

/// Each snowy block must contribute exactly one conversion. An empty
/// state list or one holding only `snowy=true` states would otherwise
/// build a feature whose ground never turns snowy, and extra
/// conversions mean a block gained a property this table cannot
/// represent; both are corrupt bindings, refused at construction
/// instead of degrading every placement silently.
fn require_one_snowy_conversion(before: usize, after: usize) -> Result<(), DecodeError> {
    if after == before + 1 {
        Ok(())
    } else {
        Err(DecodeError::Field("snowy conversions"))
    }
}

/// Only an exact `snowy=false` state converts and only an exact
/// `snowy=true` state is already snowy. A missing property or any
/// other value is a corrupt binding: cloning such a descriptor and
/// inserting `snowy=true` could still resolve to the true state, so
/// construction used to silently treat that state as the false
/// source (and the real false state, if any, then either never
/// converted or tripped the one-conversion check for the wrong
/// reason). Refuse it here instead.
fn snowy_needs_conversion(value: Option<&str>) -> Result<bool, DecodeError> {
    match value {
        Some("false") => Ok(true),
        Some("true") => Ok(false),
        _ => Err(DecodeError::Field("snowy state")),
    }
}

/// Every state listed under a snowy block (and each freeze default
/// below) must belong to that block.
/// Without this check a foreign `snowy=false` state in, say, the
/// grass list counts as grass's one required conversion (the target
/// resolves through the foreign descriptor's own name), so
/// construction succeeds while real grass ground never turns snowy;
/// a foreign `snowy=true` state is silently skipped, masking the
/// corrupt list entirely. The descriptor name may carry the
/// `minecraft:` namespace or not, so both spellings of the expected
/// block are accepted and anything else is refused.
fn require_block_name(
    actual: &str,
    expected: &str,
    field: &'static str,
) -> Result<(), DecodeError> {
    let bare = expected.strip_prefix("minecraft:").unwrap_or(expected);
    if actual == expected || actual == bare {
        Ok(())
    } else {
        Err(DecodeError::Field(field))
    }
}

/// The ice/snow defaults must be exactly vanilla's default states:
/// propertyless ice and one-layer snow. `default_state` is a bare
/// defaults-table lookup with no descriptor check, so a corrupt
/// registry default (snow at `layers=8`, or ice pointing at another
/// block's state) used to be accepted here and then written over
/// every frozen/snowed column of every chunk, while the snowy
/// conversions above were already refused for far smaller
/// mismatches. Refuse it at construction instead.
fn require_freeze_default(
    actual: &str,
    expected: &str,
    property_count: usize,
    layers: Option<&str>,
) -> Result<(), DecodeError> {
    require_block_name(actual, expected, "freezing block")?;
    let valid = match expected {
        "minecraft:ice" => property_count == 0,
        _ => property_count == 1 && layers == Some("1"),
    };
    if valid {
        Ok(())
    } else {
        Err(DecodeError::Field("freezing block state"))
    }
}

impl SnowAndFreezeFeature {
    pub fn new(bindings: &FeatureBlockBindings<'_>) -> Result<Self, DecodeError> {
        let registry = bindings.registry();
        let get = |name| -> Result<BlockStateId, DecodeError> {
            let id = registry
                .default_state(name)
                .ok_or_else(|| DecodeError::Registry(format!("unknown freezing block {name}")))?;
            let descriptor = registry
                .state(id)
                .ok_or(DecodeError::Field("freezing block state"))?;
            require_freeze_default(
                &descriptor.name,
                name,
                descriptor.properties.len(),
                descriptor
                    .properties
                    .get("layers")
                    .map(|value| value.as_str()),
            )?;
            Ok(id)
        };
        // These are the pinned registry's blocks with SnowyBlock.SNOWY.
        // Exactly six states (three blocks, snowy false/true), so the
        // conversions live in a fixed inline array: no Vec or Arc heap
        // allocation at construction, and `place` only ever scans it
        // linearly, never by key order. The placeholder identity
        // entries are all overwritten once every block has contributed
        // its one conversion (checked per block below).
        let mut snowy = [(BlockStateId(0), BlockStateId(0)); 3];
        let mut snowy_len = 0;
        for name in [
            "minecraft:grass_block",
            "minecraft:podzol",
            "minecraft:mycelium",
        ] {
            let before = snowy_len;
            for state in bindings
                .blocks
                .get(name)
                .ok_or(DecodeError::Field("snowy block"))?
                .iter()
            {
                let descriptor = registry
                    .state(*state)
                    .ok_or(DecodeError::Field("snowy state"))?;
                require_block_name(&descriptor.name, name, "snowy block")?;
                // A state already snowy=true maps to itself; keeping it
                // would rewrite the same state (dirtying/updating the
                // column) for every snow column over such ground.
                // Skipping it here also halves construction: no
                // descriptor clone (property map + strings) and no
                // registry id lookup for the three true states.
                if !snowy_needs_conversion(
                    descriptor
                        .properties
                        .get("snowy")
                        .map(|value| value.as_str()),
                )? {
                    continue;
                }
                // The pinned blocks carry `snowy` as their only
                // property, so the true state resolves by name +
                // that one property with no descriptor clone and no
                // owned strings at all. A state with further
                // properties keeps the general clone-and-insert
                // path, preserving them exactly.
                let target = if descriptor.properties.len() == 1 {
                    registry.id_by_properties(&descriptor.name, &[("snowy", "true")])
                } else {
                    let mut descriptor = descriptor.clone();
                    descriptor
                        .properties
                        .insert("snowy".to_owned(), "true".to_owned());
                    registry.id(&descriptor)
                }
                .ok_or(DecodeError::Field("snowy true state"))?;
                push_snowy(&mut snowy, &mut snowy_len, *state, target)?;
            }
            require_one_snowy_conversion(before, snowy_len)?;
        }
        Ok(Self {
            ice: get("minecraft:ice")?,
            snow: get("minecraft:snow")?,
            snowy,
        })
    }
    pub fn place<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        origin: [i32; 3],
    ) -> Result<bool, SnowAndFreezeError<W::Error>> {
        // Snapshot the fixed configuration once. Every column calls
        // into `&mut W`, so without locals the compiler must reload
        // `self.ice`/`self.snow`/the snowy table through `&self`
        // after each query and write: it cannot prove `W` does not
        // alias the feature through interior mutability. The feature
        // is immutable configuration for the whole 16x16 placement,
        // so one snapshot is the correct semantics and stays in
        // registers across all 256 columns.
        let ice = self.ice;
        let snow = self.snow;
        let snowy_table = self.snowy;
        // Vanilla iterates `BlockPos.betweenClosed(pos, pos.offset(15,
        // 0, 15))`: x fastest, then z. That order is observable when a
        // column fails midway (which columns are already written) and
        // in the world's write/postprocessing sequence, and it walks
        // the heightmap (`x + z * 16`) and section (`z << 4 | x`)
        // storage sequentially instead of striding by 16 per column.
        for dz in 0..16 {
            for dx in 0..16 {
                let x = origin[0].wrapping_add(dx);
                let z = origin[2].wrapping_add(dz);
                let y = world
                    .height(HeightmapType::MotionBlocking, x, z)
                    .map_err(SnowAndFreezeError::Query)?;
                let top = [x, y, z];
                let below = [x, y.wrapping_sub(1), z];
                let biome = world
                    .biome_identity(top)
                    .map_err(SnowAndFreezeError::Query)?;
                // `biome_should_freeze` is only true for a liquid water
                // block at `below`, so after this attempt `below` holds
                // water (rejected write) or ice (accepted write); neither
                // has a snowy variant, whatever the write's outcome.
                let freeze_eligible = world
                    .biome_should_freeze(biome, below, false)
                    .map_err(SnowAndFreezeError::Query)?;
                if freeze_eligible {
                    world
                        .set_block(below, ice, 2)
                        .map_err(SnowAndFreezeError::World)?;
                }
                if world
                    .biome_should_snow(biome, top)
                    .map_err(SnowAndFreezeError::Query)?
                {
                    // Only an accepted snow write proves snow now sits on
                    // `below`; a rejected one (e.g. `top` past the upgrade
                    // write height while `below` is still inside it) must
                    // not mark the ground snowy with no snow above it, and
                    // needs no `below` read at all.
                    let snowed = world
                        .set_block(top, snow, 2)
                        .map_err(SnowAndFreezeError::World)?;
                    // A freeze-eligible column needs no read of `below`:
                    // it holds water or ice (see above), never a snowy
                    // variant. Skipping the read saves one query per such
                    // column and cannot fail the placement spuriously if
                    // that read would have errored.
                    if snowed && !freeze_eligible {
                        let state = world.block(below).map_err(SnowAndFreezeError::World)?;
                        // Unrolled scan of the fixed three-entry
                        // table, in table order (first source wins,
                        // as with `find`): no iterator/closure
                        // machinery in the per-column path.
                        let converted = if state == snowy_table[0].0 {
                            Some(snowy_table[0].1)
                        } else if state == snowy_table[1].0 {
                            Some(snowy_table[1].1)
                        } else if state == snowy_table[2].0 {
                            Some(snowy_table[2].1)
                        } else {
                            None
                        };
                        if let Some(snowy) = converted {
                            if snowy != state {
                                world
                                    .set_block(below, snowy, 2)
                                    .map_err(SnowAndFreezeError::World)?;
                            }
                        }
                    }
                }
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worldgen::{anchor::WorldGenerationContext, biome::BiomeId};

    const ICE: BlockStateId = BlockStateId(10);
    const SNOW: BlockStateId = BlockStateId(11);
    const WATER: BlockStateId = BlockStateId(12);
    const GRASS: BlockStateId = BlockStateId(20);
    const SNOWY_GRASS: BlockStateId = BlockStateId(21);
    const PODZOL: BlockStateId = BlockStateId(22);
    const SNOWY_PODZOL: BlockStateId = BlockStateId(23);
    const STONE: BlockStateId = BlockStateId(24);
    const MYCELIUM: BlockStateId = BlockStateId(25);
    const SNOWY_MYCELIUM: BlockStateId = BlockStateId(26);

    struct World {
        freeze: bool,
        snow: bool,
        reject_ice: bool,
        reject_snow: bool,
        fail_reads: bool,
        below: BlockStateId,
        reads: usize,
        writes: Vec<([i32; 3], BlockStateId, i32)>,
    }
    impl FeatureWorld for World {
        type Error = String;
        fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, String> {
            self.reads += 1;
            if self.fail_reads {
                return Err("below read must not happen".to_owned());
            }
            Ok(self
                .writes
                .iter()
                .rev()
                .find(|(pos, _, _)| *pos == position)
                .map_or(self.below, |(_, state, _)| *state))
        }
        fn set_block(
            &mut self,
            position: [i32; 3],
            state: BlockStateId,
            flags: i32,
        ) -> Result<bool, String> {
            if (self.reject_ice && state == ICE) || (self.reject_snow && state == SNOW) {
                return Ok(false);
            }
            self.writes.push((position, state, flags));
            Ok(true)
        }
    }
    impl PlacementContext for World {
        fn generation(&self) -> WorldGenerationContext {
            WorldGenerationContext::new(-64, 384, 63)
        }
        fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
            Ok(-64)
        }
        fn height(
            &mut self,
            _: HeightmapType,
            _: i32,
            _: i32,
        ) -> Result<i32, PlacementQueryError> {
            Ok(64)
        }
        fn biome_identity(
            &mut self,
            _: [i32; 3],
        ) -> Result<BiomeId, PlacementQueryError> {
            Ok(BiomeId(0))
        }
        fn biome_should_freeze(
            &mut self,
            _: BiomeId,
            _: [i32; 3],
            _: bool,
        ) -> Result<bool, PlacementQueryError> {
            Ok(self.freeze)
        }
        fn biome_should_snow(
            &mut self,
            _: BiomeId,
            _: [i32; 3],
        ) -> Result<bool, PlacementQueryError> {
            Ok(self.snow)
        }
    }

    fn feature() -> SnowAndFreezeFeature {
        SnowAndFreezeFeature {
            ice: ICE,
            snow: SNOW,
            // Includes the identity entry `new` no longer stores, so
            // `place` itself must not rewrite an already-snowy state.
            snowy: [
                (GRASS, SNOWY_GRASS),
                (PODZOL, SNOWY_PODZOL),
                (SNOWY_GRASS, SNOWY_GRASS),
            ],
        }
    }
    fn world(freeze: bool, reject_ice: bool, below: BlockStateId) -> World {
        World {
            freeze,
            snow: true,
            reject_ice,
            reject_snow: false,
            fail_reads: false,
            below,
            reads: 0,
            writes: Vec::new(),
        }
    }
    fn count(world: &World, state: BlockStateId, y: i32) -> usize {
        world
            .writes
            .iter()
            .filter(|(pos, written, flags)| *written == state && pos[1] == y && *flags == 2)
            .count()
    }

    #[test]
    fn frozen_columns_skip_the_below_read() {
        let mut world = world(true, false, GRASS);
        assert_eq!(feature().place(&mut world, [0, 0, 0]).unwrap(), true);
        assert_eq!(world.reads, 0);
        assert_eq!(count(&world, ICE, 63), 256);
        assert_eq!(count(&world, SNOW, 64), 256);
        assert_eq!(count(&world, SNOWY_GRASS, 63), 0);
    }

    #[test]
    fn already_snowy_ground_is_not_rewritten() {
        let mut world = world(false, false, SNOWY_GRASS);
        assert_eq!(feature().place(&mut world, [0, 0, 0]).unwrap(), true);
        assert_eq!(count(&world, SNOW, 64), 256);
        assert_eq!(world.writes.len(), 256);
    }

    #[test]
    fn rejected_freeze_write_needs_no_below_read() {
        // Freeze eligibility already proves `below` is liquid water, so a
        // refused ice write leaves water there, never snowy ground: the
        // column must not be read back (here any read would even error),
        // and no snowy variant may be written under the snow.
        let mut world = world(true, true, WATER);
        world.fail_reads = true;
        assert_eq!(feature().place(&mut world, [0, 0, 0]).unwrap(), true);
        assert_eq!(world.reads, 0);
        assert_eq!(count(&world, ICE, 63), 0);
        assert_eq!(count(&world, SNOW, 64), 256);
        assert_eq!(count(&world, SNOWY_GRASS, 63), 0);
        assert_eq!(world.writes.len(), 256);
    }

    #[test]
    fn rejected_snow_write_does_not_snowy_the_ground() {
        // The snow write is refused, so no snow sits on the grass: the
        // ground must not be marked snowy, and need not even be read.
        let mut world = world(false, false, GRASS);
        world.reject_snow = true;
        assert_eq!(feature().place(&mut world, [0, 0, 0]).unwrap(), true);
        assert_eq!(world.reads, 0);
        assert_eq!(world.writes.len(), 0);
    }

    #[test]
    fn every_snowy_entry_converts_and_other_ground_does_not() {
        // The conversion table is a flat slice scanned linearly: a
        // non-first entry (podzol) must still convert, and ground
        // with no entry (stone) must keep only the snow write.
        let mut world = world(false, false, PODZOL);
        assert_eq!(feature().place(&mut world, [0, 0, 0]).unwrap(), true);
        assert_eq!(count(&world, SNOW, 64), 256);
        assert_eq!(count(&world, SNOWY_PODZOL, 63), 256);
        assert_eq!(world.writes.len(), 512);

        let mut world = world(false, false, STONE);
        assert_eq!(feature().place(&mut world, [0, 0, 0]).unwrap(), true);
        assert_eq!(count(&world, SNOW, 64), 256);
        assert_eq!(world.writes.len(), 256);
    }

    #[test]
    fn third_snowy_entry_converts() {
        // Regression for the unrolled table scan in `place`: the
        // third entry (mycelium in the pinned registry) must still
        // convert. The shared `feature()` fixture keeps an identity
        // entry third, so it never exercised a real third
        // conversion; a scan that stopped at the second entry would
        // have passed every other test while mycelium ground stayed
        // non-snowy under snow.
        let feature = SnowAndFreezeFeature {
            ice: ICE,
            snow: SNOW,
            snowy: [
                (GRASS, SNOWY_GRASS),
                (PODZOL, SNOWY_PODZOL),
                (MYCELIUM, SNOWY_MYCELIUM),
            ],
        };
        let mut world = world(false, false, MYCELIUM);
        assert_eq!(feature.place(&mut world, [0, 0, 0]).unwrap(), true);
        assert_eq!(count(&world, SNOW, 64), 256);
        assert_eq!(count(&world, SNOWY_MYCELIUM, 63), 256);
        assert_eq!(world.writes.len(), 512);
    }

    #[test]
    fn columns_are_visited_x_fastest_like_between_closed() {
        // Vanilla `betweenClosed(pos, pos.offset(15, 0, 15))` visits
        // x fastest, then z: the snow writes must run along the
        // x row at z = 0 before moving to z = 1, not down the
        // z column at x = 0. The order decides which columns are
        // already written if a later column errors.
        let mut world = world(false, false, STONE);
        assert_eq!(feature().place(&mut world, [0, 0, 0]).unwrap(), true);
        let visited: Vec<[i32; 3]> = world.writes.iter().map(|(pos, _, _)| *pos).collect();
        let expected: Vec<[i32; 3]> = (0..16)
            .flat_map(|z| (0..16).map(move |x| [x, 64, z]))
            .collect();
        assert_eq!(visited, expected);
    }

    #[test]
    fn snowy_table_drops_identity_and_duplicate_sources() {
        // Construction fills the fixed inline table instead of a
        // heap Vec/Arc: identity conversions must not be stored (they
        // would rewrite already-snowy ground), a repeated source must
        // keep only its first conversion, distinct sources survive in
        // insertion order for the linear scan, and a fourth distinct
        // source is refused instead of silently dropped.
        let mut snowy = [(BlockStateId(0), BlockStateId(0)); 3];
        let mut len = 0;
        push_snowy(&mut snowy, &mut len, GRASS, SNOWY_GRASS).unwrap();
        push_snowy(&mut snowy, &mut len, SNOWY_GRASS, SNOWY_GRASS).unwrap();
        push_snowy(&mut snowy, &mut len, GRASS, SNOWY_PODZOL).unwrap();
        push_snowy(&mut snowy, &mut len, PODZOL, SNOWY_PODZOL).unwrap();
        assert_eq!(len, 2);
        assert_eq!(
            snowy[..len],
            [(GRASS, SNOWY_GRASS), (PODZOL, SNOWY_PODZOL)]
        );
        push_snowy(&mut snowy, &mut len, STONE, SNOWY_GRASS).unwrap();
        assert_eq!(len, 3);
        assert!(push_snowy(&mut snowy, &mut len, WATER, SNOWY_GRASS).is_err());
        assert_eq!(len, 3);
        assert_eq!(snowy[2], (STONE, SNOWY_GRASS));
    }

    #[test]
    fn each_snowy_block_must_contribute_exactly_one_conversion() {
        // Regression: an empty state list (or only snowy=true states)
        // for grass/podzol/mycelium used to build a feature whose
        // ground silently never turned snowy, and extra conversions
        // were stored past the pinned three-block shape. Construction
        // now refuses both; exactly one new conversion passes.
        assert!(require_one_snowy_conversion(0, 0).is_err());
        assert!(require_one_snowy_conversion(1, 1).is_err());
        assert!(require_one_snowy_conversion(0, 2).is_err());
        assert!(require_one_snowy_conversion(0, 1).is_ok());
        assert!(require_one_snowy_conversion(2, 3).is_ok());
    }

    #[test]
    fn snowy_property_must_be_exactly_false_or_true() {
        // Regression: a state with no `snowy` property, or a value
        // other than false/true, used to be cloned, given
        // `snowy=true`, and stored as the false source whenever that
        // descriptor resolved — corrupt bindings silently building
        // a conversion from the wrong state. Only exact false
        // converts, only exact true is skipped, the rest is refused.
        assert_eq!(snowy_needs_conversion(Some("false")).unwrap(), true);
        assert_eq!(snowy_needs_conversion(Some("true")).unwrap(), false);
        assert!(snowy_needs_conversion(None).is_err());
        assert!(snowy_needs_conversion(Some("yes")).is_err());
        assert!(snowy_needs_conversion(Some("")).is_err());
        assert!(snowy_needs_conversion(Some("FALSE")).is_err());
    }

    #[test]
    fn snowy_states_must_belong_to_their_listed_block() {
        // Regression: a foreign `snowy=false` state in the grass
        // list used to count as grass's one required conversion
        // (its target resolves through its own descriptor name), so
        // construction succeeded while real grass never turned
        // snowy, and a foreign `snowy=true` state was skipped
        // silently. Both spellings of the listed block pass; any
        // other block is refused.
        assert!(require_block_name(
            "minecraft:grass_block",
            "minecraft:grass_block",
            "snowy block"
        )
        .is_ok());
        assert!(require_block_name("grass_block", "minecraft:grass_block", "snowy block").is_ok());
        assert!(require_block_name(
            "minecraft:podzol",
            "minecraft:grass_block",
            "snowy block"
        )
        .is_err());
        assert!(require_block_name("podzol", "minecraft:grass_block", "snowy block").is_err());
        assert!(require_block_name(
            "minecraft:grass",
            "minecraft:grass_block",
            "snowy block"
        )
        .is_err());
        assert!(require_block_name("", "minecraft:grass_block", "snowy block").is_err());
    }

    #[test]
    fn freeze_defaults_must_be_exactly_ice_and_one_layer_snow() {
        // Regression: the ice/snow defaults were taken from the
        // registry defaults table with no descriptor check, so a
        // corrupt default (snow at layers=8, ice pointing at
        // packed ice, a snow state carrying extra properties) was
        // written over every frozen/snowed column. Only propertyless
        // ice and exactly one-layer snow pass, in either spelling.
        assert!(require_freeze_default("minecraft:ice", "minecraft:ice", 0, None).is_ok());
        assert!(require_freeze_default("ice", "minecraft:ice", 0, None).is_ok());
        assert!(require_freeze_default("minecraft:snow", "minecraft:snow", 1, Some("1")).is_ok());
        assert!(require_freeze_default("snow", "minecraft:snow", 1, Some("1")).is_ok());
        assert!(
            require_freeze_default("minecraft:packed_ice", "minecraft:ice", 0, None).is_err()
        );
        assert!(require_freeze_default("minecraft:ice", "minecraft:ice", 1, None).is_err());
        assert!(require_freeze_default("minecraft:snow", "minecraft:snow", 1, Some("8")).is_err());
        assert!(require_freeze_default("minecraft:snow", "minecraft:snow", 0, None).is_err());
        assert!(require_freeze_default("minecraft:snow", "minecraft:snow", 2, Some("1")).is_err());
        assert!(
            require_freeze_default("minecraft:snow_block", "minecraft:snow", 0, None).is_err()
        );
    }
}
