//! One vine attachment in native direction priority order.
//!
//! Each bound state carries exactly its own face: the constructor clears
//! the other four faces instead of inheriting whatever the registry's
//! default vine state happens to carry, so a default with a face already
//! `true` cannot leak extra attachments into every placed vine (or
//! collapse two faces onto one state). Binding resolves the five states
//! through borrowed property pairs, with no cloned state or owned
//! property strings and no heap allocation for a normal property count,
//! and a default id with no state entry is a decode error rather than a
//! panic.
//!
//! Placement probes faces in that same priority order, but an air
//! neighbour is skipped without an attachment query: air has no sturdy
//! face and an empty collision shape, so the query could only answer
//! `false` after reading that same neighbour and evaluating both shape
//! checks. Reading the neighbour here trades one extra read on faces
//! whose neighbour is not air (the query re-reads it) for those two
//! shape evaluations on every air face probed; the winning face, the
//! written state and the refusal behaviour are unchanged.
//!
//! A vine neighbour is likewise settled without the query, in both
//! directions vanilla settles it: horizontally a vine has no sturdy
//! face and an empty collision shape, so the query could only answer
//! `false`, while above, vanilla's `isAcceptableNeighbour` accepts a
//! vine outright -- which the generic attachment query does not know,
//! so asking it would refuse a vine hanging from a vine, or fall
//! through to a lower-priority horizontal face. Recognising a vine in
//! any of its states means binding every face combination the
//! registry carries (a combination it does not carry is simply never
//! recognised; only a missing single-face state, which placement
//! itself writes, is a decode error), at bind time only. Recognition
//! is a 64-bit mask over the bound ids' span when that span fits --
//! the usual registry lays the combinations out contiguously, so a
//! neighbour costs one subtraction and one bit test instead of a
//! binary search's branch chain -- and falls back to binary search
//! over the same sorted ids when the span is wider than 64.
use super::{
    DecodeError,
    block_feature::{BlockFeatureError, FeatureBlockBindings},
    feature::FeatureWorld,
    placement::PlacementContext,
};
use crate::registry::BlockStateId;
use horizon_core::geometry::Direction;
const FACES: [(Direction, &str); 5] = [
    (Direction::Up, "up"),
    (Direction::North, "north"),
    (Direction::South, "south"),
    (Direction::West, "west"),
    (Direction::East, "east"),
];
#[derive(Clone, Debug)]
pub struct VinesFeature {
    air: [BlockStateId; 3],
    states: [BlockStateId; 5],
    /// Every bound vine state id, sorted, in `vine_states[..vine_count]`.
    vine_states: [BlockStateId; 32],
    vine_count: usize,
    /// Lowest bound vine id; bit `id - vine_base` of `vine_mask` is set
    /// for every bound vine id, unless the span exceeds 64 ids, in
    /// which case `vine_mask` is 0 and recognition binary-searches
    /// `vine_states` instead (see `is_vine`).
    vine_base: u32,
    vine_mask: u64,
}
impl VinesFeature {
    pub fn new(bindings: &FeatureBlockBindings<'_>) -> Result<Self, DecodeError> {
        let registry = bindings.registry();
        let default_id = registry
            .default_state("minecraft:vine")
            .ok_or(DecodeError::Field("vine block missing"))?;
        let default = registry
            .state(default_id)
            .ok_or(DecodeError::Field("vine block missing"))?;
        // The default's pairs in name order, as `id_by_properties` wants
        // them; only the face values change between the five lookups, and
        // any non-face property keeps its default value. Resolve each
        // face's slot in `pairs` once, so a lookup toggles one value
        // instead of rescanning every pair (and `FACES` for each pair)
        // on all five passes; an unresolved slot is the
        // missing-face decode error. A vine carries five faces plus at
        // most a few extras, so the pairs live in a stack buffer and
        // binding allocates nothing; a wider property set falls back to
        // a heap buffer with identical contents.
        const STACK_PAIRS: usize = 8;
        let mut stack_pairs = [("", ""); STACK_PAIRS];
        let mut heap_pairs: Vec<(&str, &str)> = Vec::new();
        let pairs: &mut [(&str, &str)] = if default.properties.len() <= STACK_PAIRS {
            for (slot, (name, value)) in stack_pairs.iter_mut().zip(&default.properties) {
                *slot = (name.as_str(), value.as_str());
            }
            &mut stack_pairs[..default.properties.len()]
        } else {
            heap_pairs.extend(
                default
                    .properties
                    .iter()
                    .map(|(name, value)| (name.as_str(), value.as_str())),
            );
            &mut heap_pairs
        };
        let mut face_slots = [usize::MAX; 5];
        for (slot, (name, _)) in pairs.iter().enumerate() {
            // Match dispatches on length first, so resolving a slot costs
            // one name comparison instead of scanning `FACES` linearly.
            let face = match *name {
                "up" => 0,
                "north" => 1,
                "south" => 2,
                "west" => 3,
                "east" => 4,
                _ => continue,
            };
            face_slots[face] = slot;
        }
        if face_slots.contains(&usize::MAX) {
            return Err(DecodeError::Field("vine face missing"));
        }
        // Bind every face combination, not only the five single-face
        // states, so placement can recognise a vine neighbour in any
        // state (see the module docs). Each lookup writes all five
        // faces from its mask, so no lookup can inherit the previous
        // combination or the dirty default; a missing combination is
        // skipped, but a missing single-face state stays a decode
        // error rather than falling back to the dirty default (which
        // is what `states` is initialised with).
        let mut states = [default_id; 5];
        let mut vine_states = [default_id; 32];
        let mut vine_count = 0;
        for mask in 0..32u8 {
            for (i, slot) in face_slots.into_iter().enumerate() {
                pairs[slot].1 = if mask & (1 << i) != 0 { "true" } else { "false" };
            }
            match registry.id_by_properties(&default.name, &*pairs) {
                Some(id) => {
                    vine_states[vine_count] = id;
                    vine_count += 1;
                    if mask.is_power_of_two() {
                        states[mask.trailing_zeros() as usize] = id;
                    }
                }
                None if mask.is_power_of_two() => {
                    return Err(DecodeError::Field("vine face missing"));
                }
                None => {}
            }
        }
        vine_states[..vine_count].sort_unstable();
        // Fold the sorted ids into the recognition mask when their
        // span fits in 64 bits; a wider span leaves the mask 0, which
        // `is_vine` reads as "binary-search the sorted ids". At least
        // the five single-face states bound above, so `vine_count`
        // is never 0 here, but guard anyway rather than index blind.
        let mut vine_base = 0;
        let mut vine_mask = 0u64;
        if vine_count > 0 {
            vine_base = vine_states[0].0;
            if vine_states[vine_count - 1].0 - vine_base < 64 {
                for id in &vine_states[..vine_count] {
                    vine_mask |= 1u64 << (id.0 - vine_base);
                }
            }
        }
        Ok(Self {
            air: bindings.air,
            states,
            vine_states,
            vine_count,
            vine_base,
            vine_mask,
        })
    }
    fn is_vine(&self, id: BlockStateId) -> bool {
        if self.vine_mask != 0 {
            // Every bound id lies within `vine_base..vine_base + 64`,
            // so an offset outside that window (including the wrapped
            // offset of an id below the base) is simply not a vine.
            let offset = id.0.wrapping_sub(self.vine_base);
            offset < 64 && self.vine_mask >> offset & 1 != 0
        } else {
            self.vine_states[..self.vine_count]
                .binary_search(&id)
                .is_ok()
        }
    }
    pub fn place<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        p: [i32; 3],
    ) -> Result<bool, BlockFeatureError<W::Error>> {
        if !self
            .air
            .contains(&world.block(p).map_err(BlockFeatureError::World)?)
        {
            return Ok(false);
        }
        for (i, ((direction, _), state)) in FACES.into_iter().zip(self.states).enumerate() {
            // Skip an air neighbour without the attachment query (see
            // the module docs): it cannot hold a vine. A neighbour read
            // failure is a world error, like the origin read above,
            // where the query would have reported its own read of the
            // same cell as a query error; either way placement fails
            // instead of guessing a face.
            let normal = direction.normal();
            let neighbour = [
                p[0].wrapping_add(normal[0]),
                p[1].wrapping_add(normal[1]),
                p[2].wrapping_add(normal[2]),
            ];
            let neighbour_id = world.block(neighbour).map_err(BlockFeatureError::World)?;
            if self.air.contains(&neighbour_id) {
                continue;
            }
            // A vine neighbour is settled without the attachment query
            // (see the module docs): horizontally it cannot hold a
            // vine, and above it always can, query or no query. The
            // refused-write reporting matches the attach path below.
            if self.is_vine(neighbour_id) {
                if i != 0 {
                    continue;
                }
                return world
                    .set_block(p, state, 2)
                    .map_err(BlockFeatureError::World);
            }
            if world
                .attachment_at(p, direction)
                .map_err(BlockFeatureError::Query)?
            {
                // A refused write (outside the feature's write zone)
                // placed nothing, so report that instead of success;
                // retrying another face would write the same position.
                return world
                    .set_block(p, state, 2)
                    .map_err(BlockFeatureError::World);
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::super::placement::PlacementQueryError;
    use super::*;
    use crate::registry::BlockRegistry;
    use horizon_core::nbt::{Compound, JavaString, Tag};
    use std::collections::BTreeSet;

    /// Air trio, then vine states: a default already carrying the north
    /// and east faces, then the five single-face states in `FACES`
    /// order, then a plain stone -- a non-air neighbour that is not a
    /// vine, so placement tests can probe attachment without the
    /// vine-neighbour rule settling the face first.
    fn fixture() -> (BlockRegistry, VinesFeature) {
        fixture_with_extras(&[("age", "3")])
    }

    fn fixture_with_extras(extras: &[(&str, &str)]) -> (BlockRegistry, VinesFeature) {
        let (registry, feature) = try_fixture_with_extras(extras, None);
        (registry, feature.unwrap())
    }

    /// As `fixture_with_extras`, but optionally omitting one single-face
    /// state (by `FACES` index) and returning the binding result instead
    /// of unwrapping it, for the missing-state decode-error test.
    fn try_fixture_with_extras(
        extras: &[(&str, &str)],
        omit_state: Option<usize>,
    ) -> (BlockRegistry, Result<VinesFeature, DecodeError>) {
        let plain = |id: &str| Tag::compound([("id", Tag::String(id.into()))]);
        let vine = |faces: &[&str]| {
            // Non-face properties ride along so the tests prove binding
            // preserves them instead of rewriting every pair as a face.
            let properties: Compound = FACES
                .iter()
                .map(|(_, name)| {
                    (
                        JavaString::from(*name),
                        Tag::String(if faces.contains(name) { "true" } else { "false" }.into()),
                    )
                })
                .chain(extras.iter().map(|(name, value)| {
                    (JavaString::from(*name), Tag::String((*value).into()))
                }))
                .collect();
            Tag::compound([
                ("id", Tag::String("minecraft:vine".into())),
                ("properties", Tag::Compound(properties)),
            ])
        };
        let mut states = vec![
            plain("minecraft:air"),
            plain("minecraft:cave_air"),
            plain("minecraft:void_air"),
            vine(&["north", "east"]),
        ];
        states.extend(
            FACES
                .iter()
                .enumerate()
                .filter(|(i, _)| Some(*i) != omit_state)
                .map(|(_, (_, name))| vine(&[*name])),
        );
        let stone = states.len() as i32;
        states.push(plain("minecraft:stone"));
        let defaults: Compound = [
            ("minecraft:air", 0),
            ("minecraft:cave_air", 1),
            ("minecraft:void_air", 2),
            ("minecraft:vine", 3),
            ("minecraft:stone", stone),
        ]
        .into_iter()
        .map(|(name, i)| (JavaString::from(name), Tag::Int(i)))
        .collect();
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            ("states", Tag::List(states)),
            ("defaults", Tag::Compound(defaults)),
        ]))
        .unwrap();
        let bindings = FeatureBlockBindings::new(&registry, BTreeSet::new()).unwrap();
        let feature = VinesFeature::new(&bindings);
        (registry, feature)
    }

    #[test]
    fn bound_states_carry_exactly_one_face_despite_dirty_default() {
        let (registry, feature) = fixture();
        for (i, (_, face)) in FACES.into_iter().enumerate() {
            let state = registry.state(feature.states[i]).unwrap();
            for (_, name) in FACES {
                assert_eq!(
                    state.properties.get(name).map(String::as_str),
                    Some(if name == face { "true" } else { "false" }),
                    "face {face}, property {name}"
                );
            }
            assert_eq!(
                state.properties.get("age").map(String::as_str),
                Some("3"),
                "face {face}, non-face property must keep its default"
            );
        }
        let mut distinct = feature.states.to_vec();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(distinct.len(), 5);
    }

    #[test]
    fn binding_falls_back_when_property_set_exceeds_stack_buffer() {
        // Five faces plus five extras is ten pairs, past the eight-pair
        // stack buffer, so binding takes the heap fallback; it must
        // resolve the same single-face states and preserve every extra.
        // (The six-pair fixture above covers the stack-buffer path.)
        let extras = [
            ("age", "3"),
            ("extra_a", "a"),
            ("extra_b", "b"),
            ("extra_c", "c"),
            ("extra_d", "d"),
        ];
        let (registry, feature) = fixture_with_extras(&extras);
        for (i, (_, face)) in FACES.into_iter().enumerate() {
            let state = registry.state(feature.states[i]).unwrap();
            for (_, name) in FACES {
                assert_eq!(
                    state.properties.get(name).map(String::as_str),
                    Some(if name == face { "true" } else { "false" }),
                    "face {face}, property {name}"
                );
            }
            for (name, value) in extras {
                assert_eq!(
                    state.properties.get(name).map(String::as_str),
                    Some(value),
                    "face {face}, extra {name} must keep its default"
                );
            }
        }
    }

    #[test]
    fn binding_errors_when_a_single_face_state_is_missing() {
        // Omit each single-face state in turn: binding must fail closed
        // with the missing-face decode error for every face, never panic
        // and never fall back to the dirty two-face default (which is
        // what `states` is initialised with) or to a neighbouring face's
        // state left over from the toggle loop.
        for omit in 0..FACES.len() {
            let (_, feature) = try_fixture_with_extras(&[("age", "3")], Some(omit));
            assert!(
                matches!(feature, Err(DecodeError::Field("vine face missing"))),
                "omitting {} state must be a decode error, got {feature:?}",
                FACES[omit].1
            );
        }
    }

    struct World {
        origin: BlockStateId,
        /// Neighbour state per face, in `FACES` order around the origin
        /// `[0, 64, 0]` every test places at: placement reads the
        /// neighbour itself to skip air faces, so the mock must answer
        /// per position instead of reporting the origin everywhere.
        neighbours: [BlockStateId; 5],
        attach: Vec<Direction>,
        queries: Vec<Direction>,
        writes: Vec<BlockStateId>,
        accept: bool,
    }
    impl FeatureWorld for World {
        type Error = std::io::Error;
        fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, Self::Error> {
            Ok(match position {
                [0, 65, 0] => self.neighbours[0],
                [0, 64, -1] => self.neighbours[1],
                [0, 64, 1] => self.neighbours[2],
                [-1, 64, 0] => self.neighbours[3],
                [1, 64, 0] => self.neighbours[4],
                _ => self.origin,
            })
        }
        fn set_block(
            &mut self,
            _position: [i32; 3],
            state: BlockStateId,
            _flags: i32,
        ) -> Result<bool, Self::Error> {
            self.writes.push(state);
            Ok(self.accept)
        }
    }
    impl PlacementContext for World {
        fn attachment_at(
            &mut self,
            _position: [i32; 3],
            direction: Direction,
        ) -> Result<bool, PlacementQueryError> {
            self.queries.push(direction);
            Ok(self.attach.contains(&direction))
        }
    }

    #[test]
    fn place_uses_priority_order_and_air_gate() {
        let (registry, feature) = fixture();
        let air = registry.default_state("minecraft:air").unwrap();
        // A non-air, non-vine neighbour on every face, so no face is
        // skipped as air or settled by the vine-neighbour rule and the
        // attachment probes below run in full. (This used to be the
        // vine default itself, which the vine rule now hangs from
        // above without ever querying -- the priority assertions
        // below then never exercised the probe order at all.)
        let solid = registry.default_state("minecraft:stone").unwrap();
        // East could attach too, but north wins and east is never queried.
        let mut world = World {
            origin: air,
            neighbours: [solid; 5],
            attach: vec![Direction::East, Direction::North],
            queries: Vec::new(),
            writes: Vec::new(),
            accept: true,
        };
        assert!(feature.place(&mut world, [0, 64, 0]).unwrap());
        assert_eq!(world.queries, [Direction::Up, Direction::North]);
        assert_eq!(world.writes, [feature.states[1]]);
        // No attachable face: all five probed in order, nothing written.
        let mut world = World {
            origin: air,
            neighbours: [solid; 5],
            attach: Vec::new(),
            queries: Vec::new(),
            writes: Vec::new(),
            accept: true,
        };
        assert!(!feature.place(&mut world, [0, 64, 0]).unwrap());
        assert_eq!(
            world.queries,
            [
                Direction::Up,
                Direction::North,
                Direction::South,
                Direction::West,
                Direction::East
            ]
        );
        assert!(world.writes.is_empty());
        // Non-air origin: refused before any attachment query.
        let mut world = World {
            origin: solid,
            neighbours: [solid; 5],
            attach: vec![Direction::Up],
            queries: Vec::new(),
            writes: Vec::new(),
            accept: true,
        };
        assert!(!feature.place(&mut world, [0, 64, 0]).unwrap());
        assert!(world.queries.is_empty());
        assert!(world.writes.is_empty());
        // Refused write (outside the write zone): nothing was placed, so
        // place reports false after the single attempt, without probing
        // the remaining faces for the same position.
        let mut world = World {
            origin: air,
            neighbours: [solid; 5],
            attach: vec![Direction::Up, Direction::North],
            queries: Vec::new(),
            writes: Vec::new(),
            accept: false,
        };
        assert!(!feature.place(&mut world, [0, 64, 0]).unwrap());
        assert_eq!(world.queries, [Direction::Up]);
        assert_eq!(world.writes, [feature.states[0]]);
    }

    #[test]
    fn place_skips_air_neighbours_without_attachment_query() {
        let (registry, feature) = fixture();
        let air = registry.default_state("minecraft:air").unwrap();
        let cave_air = registry.default_state("minecraft:cave_air").unwrap();
        let void_air = registry.default_state("minecraft:void_air").unwrap();
        // Stone, not the vine default: a vine neighbour north would be
        // settled by the vine rule without a query, masking whether
        // the air faces around it were skipped or probed.
        let solid = registry.default_state("minecraft:stone").unwrap();
        // Up, south, west and east neighbours are the three airs (west
        // repeats plain air): none of them may cost an attachment
        // query, even though the mock would happily attach there, and
        // the one solid neighbour still wins its face in order.
        let mut world = World {
            origin: air,
            neighbours: [air, solid, cave_air, air, void_air],
            attach: vec![
                Direction::Up,
                Direction::North,
                Direction::South,
                Direction::West,
                Direction::East,
            ],
            queries: Vec::new(),
            writes: Vec::new(),
            accept: true,
        };
        assert!(feature.place(&mut world, [0, 64, 0]).unwrap());
        assert_eq!(world.queries, [Direction::North]);
        assert_eq!(world.writes, [feature.states[1]]);
        // Every neighbour air: nothing can hold the vine, so placement
        // reports false with no attachment query and no write at all,
        // where probing every face used to ask five times.
        let mut world = World {
            origin: cave_air,
            neighbours: [air, cave_air, void_air, air, cave_air],
            attach: vec![
                Direction::Up,
                Direction::North,
                Direction::South,
                Direction::West,
                Direction::East,
            ],
            queries: Vec::new(),
            writes: Vec::new(),
            accept: true,
        };
        assert!(!feature.place(&mut world, [0, 64, 0]).unwrap());
        assert!(world.queries.is_empty());
        assert!(world.writes.is_empty());
    }

    #[test]
    fn place_hangs_from_vine_above_and_skips_vine_neighbours() {
        let (registry, feature) = fixture();
        let air = registry.default_state("minecraft:air").unwrap();
        // The fixture default is a multi-face (north+east) vine: a vine
        // above in a state placement itself never writes must still be
        // recognised, hang the new vine with the up face, and win over
        // the north face the mock would attach to, all without an
        // attachment query -- the generic query knows no vine-above
        // rule and would refuse the up face outright.
        let vine_above = registry.default_state("minecraft:vine").unwrap();
        let mut world = World {
            origin: air,
            neighbours: [vine_above, feature.states[2], air, air, air],
            attach: vec![Direction::North],
            queries: Vec::new(),
            writes: Vec::new(),
            accept: true,
        };
        assert!(feature.place(&mut world, [0, 64, 0]).unwrap());
        assert!(world.queries.is_empty());
        assert_eq!(world.writes, [feature.states[0]]);
        // A vine neighbour horizontally cannot hold a vine, even
        // though the mock would attach there: no query, no write.
        let mut world = World {
            origin: air,
            neighbours: [air, feature.states[2], air, air, air],
            attach: vec![Direction::North],
            queries: Vec::new(),
            writes: Vec::new(),
            accept: true,
        };
        assert!(!feature.place(&mut world, [0, 64, 0]).unwrap());
        assert!(world.queries.is_empty());
        assert!(world.writes.is_empty());
        // Refused write while hanging: reported as not placed, after
        // the single attempt, like the attach path.
        let mut world = World {
            origin: air,
            neighbours: [vine_above, air, air, air, air],
            attach: Vec::new(),
            queries: Vec::new(),
            writes: Vec::new(),
            accept: false,
        };
        assert!(!feature.place(&mut world, [0, 64, 0]).unwrap());
        assert!(world.queries.is_empty());
        assert_eq!(world.writes, [feature.states[0]]);
    }

    #[test]
    fn vine_recognition_mask_and_wide_span_fallback() {
        let (registry, feature) = fixture();
        // The fixture's bound ids span a few ids, so binding must have
        // taken the mask path, and the mask must recognise exactly the
        // bound vine states -- not the stone right after them, not
        // air below the base, and not a far-off id.
        assert_ne!(feature.vine_mask, 0);
        assert!(feature.is_vine(registry.default_state("minecraft:vine").unwrap()));
        for state in feature.states {
            assert!(feature.is_vine(state));
        }
        assert!(!feature.is_vine(registry.default_state("minecraft:stone").unwrap()));
        assert!(!feature.is_vine(registry.default_state("minecraft:air").unwrap()));
        assert!(!feature.is_vine(BlockStateId(feature.vine_base + 64)));
        assert!(!feature.is_vine(BlockStateId(u32::MAX)));
        // A registry scattering vine ids over more than 64 ids leaves
        // the mask 0 at bind time; recognition must then binary-search
        // the sorted ids, in placement too: the wide-spread vine above
        // still hangs the new vine with no query, while an id inside
        // the span that is not a vine still goes to the query.
        let air = registry.default_state("minecraft:air").unwrap();
        let mut wide = feature.clone();
        wide.vine_states = [BlockStateId(0); 32];
        wide.vine_states[0] = BlockStateId(10);
        wide.vine_states[1] = BlockStateId(200);
        wide.vine_count = 2;
        wide.vine_base = 10;
        wide.vine_mask = 0;
        assert!(wide.is_vine(BlockStateId(10)));
        assert!(wide.is_vine(BlockStateId(200)));
        assert!(!wide.is_vine(BlockStateId(11)));
        assert!(!wide.is_vine(BlockStateId(199)));
        let mut world = World {
            origin: air,
            neighbours: [BlockStateId(200), air, air, air, air],
            attach: Vec::new(),
            queries: Vec::new(),
            writes: Vec::new(),
            accept: true,
        };
        assert!(wide.place(&mut world, [0, 64, 0]).unwrap());
        assert!(world.queries.is_empty());
        assert_eq!(world.writes, [wide.states[0]]);
        let mut world = World {
            origin: air,
            neighbours: [BlockStateId(11), air, air, air, air],
            attach: vec![Direction::Up],
            queries: Vec::new(),
            writes: Vec::new(),
            accept: true,
        };
        assert!(wide.place(&mut world, [0, 64, 0]).unwrap());
        assert_eq!(world.queries, [Direction::Up]);
        assert_eq!(world.writes, [wide.states[0]]);
    }
}
