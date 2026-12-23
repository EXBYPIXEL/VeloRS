//! Native simple-block feature selection, survival and ordered placement.
use super::feature::FeatureWorld;
use super::{
    DecodeError,
    placement::{PlacementContext, PlacementQueryError},
    state_provider::{
        BlockStateProvider, StateProviderBindings, StateProviderCatalog, StateProviderError,
    },
};
use crate::block_placement::{BlockPlacement, BlockPlacementBindings, BlockPlacementError};
use horizon_core::random::RandomSource;
use serde::de::{self, MapAccess, Visitor};
use serde_json::value::RawValue;
use std::sync::Arc;

/// The two fields the codec reads, borrowed from the input.
///
/// A `BTreeMap<String, &RawValue>` allocated a `String` and a tree
/// node for every key (including unknown fields) only to look two
/// of them up. This visitor stores just the two borrowed values:
/// keys are classified in place (see `FieldKey`), unknown values
/// are scanned and dropped, duplicate keys resolve last-wins, and
/// a `null` value reads as absent exactly as the map decode did.
struct SimpleBlockFields<'a> {
    to_place: Option<&'a RawValue>,
    schedule_tick: Option<&'a RawValue>,
}

/// A map key reduced to which codec field it names, if any.
///
/// Classifying during deserialization keeps the key itself
/// unowned, as in `settings`: `serde_json` hands an unescaped key
/// over as a borrowed slice and an escaped one as a slice of its
/// scratch buffer (`visit_borrowed_str` / `visit_str`), and both
/// are matched here before either can be copied. Decoding the key
/// as `Cow<str>` instead allocated a fresh `String` for every
/// key — serde's `Cow` decode always goes through the owned
/// `String` decode, escaped or not — including the `type` and
/// unknown keys whose values are then thrown away.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FieldKey {
    ToPlace,
    ScheduleTick,
    Unknown,
}
impl FieldKey {
    fn classify(key: &str) -> Self {
        match key.as_bytes() {
            b"to_place" => Self::ToPlace,
            b"schedule_tick" => Self::ScheduleTick,
            _ => Self::Unknown,
        }
    }
}
impl<'de> serde::Deserialize<'de> for FieldKey {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct FieldKeyVisitor;
        impl<'de> Visitor<'de> for FieldKeyVisitor {
            type Value = FieldKey;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a simple block field name")
            }
            fn visit_borrowed_str<E: de::Error>(self, key: &'de str) -> Result<Self::Value, E> {
                Ok(FieldKey::classify(key))
            }
            fn visit_str<E: de::Error>(self, key: &str) -> Result<Self::Value, E> {
                Ok(FieldKey::classify(key))
            }
        }
        deserializer.deserialize_identifier(FieldKeyVisitor)
    }
}
impl<'de> serde::Deserialize<'de> for SimpleBlockFields<'de> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct FieldsVisitor;
        impl<'de> Visitor<'de> for FieldsVisitor {
            type Value = SimpleBlockFields<'de>;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a simple block feature object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut fields = SimpleBlockFields {
                    to_place: None,
                    schedule_tick: None,
                };
                while let Some(key) = map.next_key::<FieldKey>()? {
                    match key {
                        FieldKey::ToPlace => fields.to_place = map.next_value()?,
                        FieldKey::ScheduleTick => fields.schedule_tick = map.next_value()?,
                        FieldKey::Unknown => {
                            map.next_value::<de::IgnoredAny>()?;
                        }
                    }
                }
                Ok(fields)
            }
        }
        deserializer.deserialize_map(FieldsVisitor)
    }
}

/// Immutable state providers and placement transitions share one registry.
#[derive(Clone, Debug)]
pub struct SimpleBlockFeature {
    provider: BlockStateProvider,
    placement: Arc<BlockPlacement>,
    schedule_tick: bool,
}
#[derive(Debug)]
pub enum SimpleBlockError<E> {
    Provider(StateProviderError<E>),
    Placement(BlockPlacementError<E>),
    Query(PlacementQueryError),
}
impl<E: std::fmt::Display> std::fmt::Display for SimpleBlockError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Provider(e) => e.fmt(f),
            Self::Placement(e) => e.fmt(f),
            Self::Query(e) => e.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for SimpleBlockError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        // `Display` forwards the inner message, but without
        // `source` the chain stopped here: callers walking
        // `Error::source` (context/diagnostic reporting) lost the
        // provider, placement, or query cause entirely.
        match self {
            Self::Provider(e) => Some(e),
            Self::Placement(e) => Some(e),
            Self::Query(e) => Some(e),
        }
    }
}
impl SimpleBlockFeature {
    /// Decode the feature's map codec, including optional named providers.
    pub fn from_json(
        json: &str,
        providers: &StateProviderBindings<'_>,
        catalog: &StateProviderCatalog,
        placement: &BlockPlacementBindings<'_>,
    ) -> Result<Self, DecodeError> {
        Self::decode(json, providers, catalog, placement, 0, &mut 65536)
    }
    pub(crate) fn decode(
        json: &str,
        providers: &StateProviderBindings<'_>,
        catalog: &StateProviderCatalog,
        placement: &BlockPlacementBindings<'_>,
        depth: usize,
        remaining: &mut usize,
    ) -> Result<Self, DecodeError> {
        // Same depth/work guard as the sibling feature decoders
        // (`block_pile`, `disk`, `block_column`): without it an
        // exhausted budget or excessive depth still scanned the
        // whole object (unknown fields included) and only failed
        // inside the provider decode, or reported a missing
        // `to_place` instead of the work limit. Charge one unit
        // for this node so a graph of simple blocks cannot expand
        // past the shared budget uncounted.
        if depth > 128 || *remaining == 0 {
            return Err(DecodeError::Field("simple block depth or work"));
        }
        *remaining -= 1;
        if !std::ptr::eq(providers.registry(), placement.registry()) {
            return Err(DecodeError::Field("simple block registry identity"));
        }
        // Borrowed fields, as in `feature_graph`: the owned `Object`
        // map copied every raw subtree, including a potentially large
        // `to_place` provider, only for the provider decoder to
        // re-parse the copy. Borrowing keeps decode a scan of the
        // input. One leading BOM is stripped so the public root
        // entry point accepts the same Windows/Android-authored pack
        // JSON as the other worldgen roots (a nested slice of an
        // already-validated document cannot start with one; a
        // doubled BOM stays invalid).
        let json = json.strip_prefix('\u{feff}').unwrap_or(json);
        let fields: SimpleBlockFields<'_> = serde_json::from_str(json)?;
        let to_place = fields.to_place.ok_or(DecodeError::Field("to_place"))?;
        // Validate the cheap scalar before expanding the provider:
        // a malformed `schedule_tick` previously paid the full
        // (potentially budget-sized) provider decode, consumed
        // shared budget, and only then failed — with the provider's
        // error masking it when both were invalid. The only valid
        // raw values are the two JSON literals, so match them
        // directly instead of building a `serde_json` parser for
        // every feature decoded; anything else still goes through
        // the parser so the reported error stays `DecodeError::Json`
        // exactly as before. A `RawValue` slice is the exact value
        // with no surrounding whitespace (the parser skips it before
        // capturing and ends at the value's end), so no trim scan is
        // needed before matching; the whitespace-literal regression
        // test below pins that guarantee.
        let schedule_tick = match fields.schedule_tick {
            None => false,
            Some(v) => match v.get() {
                "true" => true,
                "false" => false,
                other => serde_json::from_str::<bool>(other)?,
            },
        };
        let provider =
            catalog.provider_with_budget(to_place.get(), providers, depth + 1, remaining)?;
        Ok(Self {
            provider,
            placement: placement.operations(),
            schedule_tick,
        })
    }
    pub fn place<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        random: &mut impl RandomSource,
        position: [i32; 3],
    ) -> Result<bool, SimpleBlockError<W::Error>> {
        let Some(state) = self
            .provider
            .get_optional_state(world, random, position)
            .map_err(SimpleBlockError::Provider)?
        else {
            return Ok(false);
        };
        if !world
            .block_survives(state, position)
            .map_err(SimpleBlockError::Query)?
        {
            return Ok(false);
        }
        // Vanilla `SimpleBlockFeature.place` places first and only
        // then schedules the candidate's tick: a refused placement
        // (a double plant whose cell above is not empty, reported
        // `Ok(false)` by the placement layer) returns false with no
        // tick queued for a block that never landed. A refused
        // *write* is different: the placement layer still reports
        // success for it, as vanilla `setBlock`/`placeAt` do, so the
        // tick below is queued even when the old block stays.
        if !self
            .placement
            .place(world, state, position, 2)
            .map_err(SimpleBlockError::Placement)?
        {
            return Ok(false);
        }
        if self.schedule_tick {
            self.placement
                .schedule_tick(world, state, position, 1)
                .map_err(SimpleBlockError::Placement)?;
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        block_properties::BlockPropertiesRegistry,
        collision::CachedCollisionRegistry,
        registry::{BlockRegistry, BlockStateId},
    };
    use horizon_core::{nbt::Tag, random::LegacyRandom};
    use std::collections::{BTreeMap, BTreeSet};

    #[derive(Default)]
    struct World {
        events: Vec<&'static str>,
        written: Vec<BlockStateId>,
        tick: Option<([i32; 3], BlockStateId, i32)>,
        // Every cell reads as stone: the double-plant placement's
        // first query is the cell above, so it refuses as occupied.
        above_occupied: bool,
    }
    impl FeatureWorld for World {
        type Error = std::convert::Infallible;
        fn block(&mut self, _position: [i32; 3]) -> Result<BlockStateId, Self::Error> {
            Ok(BlockStateId(u32::from(self.above_occupied)))
        }
        fn set_block(
            &mut self,
            _position: [i32; 3],
            state: BlockStateId,
            _flags: i32,
        ) -> Result<bool, Self::Error> {
            self.events.push("set");
            self.written.push(state);
            // Refused write: the old block stays, as outside the
            // writable region.
            Ok(false)
        }
    }
    impl PlacementContext for World {
        fn generation(&self) -> super::super::anchor::WorldGenerationContext {
            super::super::anchor::WorldGenerationContext::new(-64, 384, 63)
        }
        fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
            Ok(-64)
        }
        fn height(
            &mut self,
            _kind: crate::heightmap::HeightmapType,
            _x: i32,
            _z: i32,
        ) -> Result<i32, PlacementQueryError> {
            Err(PlacementQueryError::Unavailable)
        }
        fn block_survives(
            &mut self,
            _state: BlockStateId,
            _position: [i32; 3],
        ) -> Result<bool, PlacementQueryError> {
            Ok(true)
        }
        fn schedule_block_tick(
            &mut self,
            position: [i32; 3],
            block: BlockStateId,
            delay: i32,
        ) -> Result<(), PlacementQueryError> {
            self.events.push("tick");
            self.tick = Some((position, block, delay));
            Ok(())
        }
    }

    fn feature(schedule_tick: bool, block: &str) -> SimpleBlockFeature {
        let json = format!(
            r#"{{"to_place":{{"id":"{block}"}},"schedule_tick":{schedule_tick}}}"#
        );
        feature_from_json(&json).unwrap()
    }

    fn feature_from_json(json: &str) -> Result<SimpleBlockFeature, DecodeError> {
        feature_from_json_budget(json, 0, &mut 65536)
    }

    fn feature_from_json_budget(
        json: &str,
        depth: usize,
        remaining: &mut usize,
    ) -> Result<SimpleBlockFeature, DecodeError> {
        let names = ["minecraft:air", "minecraft:stone"];
        let mut states: Vec<Tag> = names
            .iter()
            .map(|name| Tag::String((*name).into()))
            .collect();
        // Placement binds all 2 * 3^4 moss transitions even when no
        // mossy carpet is bound; synthetic states, not game data.
        for bottom in ["false", "true"] {
            for code in 0..81 {
                let mut n = code;
                let mut props = BTreeMap::from([("bottom".into(), Tag::String(bottom.into()))]);
                for side in ["north", "east", "south", "west"] {
                    props.insert(
                        side.into(),
                        Tag::String(["none", "low", "tall"][n % 3].into()),
                    );
                    n /= 3;
                }
                states.push(Tag::compound([
                    ("id", Tag::String("minecraft:pale_moss_carpet".into())),
                    ("properties", Tag::Compound(props)),
                ]));
            }
        }
        // Synthetic double plant: all half/waterlogged transitions,
        // defaulting to the lower, dry half.
        let tall_grass_default = states.len();
        for half in ["lower", "upper"] {
            for waterlogged in ["false", "true"] {
                states.push(Tag::compound([
                    ("id", Tag::String("minecraft:tall_grass".into())),
                    (
                        "properties",
                        Tag::Compound(BTreeMap::from([
                            ("half".into(), Tag::String(half.into())),
                            ("waterlogged".into(), Tag::String(waterlogged.into())),
                        ])),
                    ),
                ]));
            }
        }
        let mut defaults: BTreeMap<_, _> = names
            .iter()
            .enumerate()
            .map(|(i, name)| ((*name).into(), Tag::Int(i as i32)))
            .collect();
        defaults.insert("minecraft:pale_moss_carpet".into(), Tag::Int(2));
        defaults.insert(
            "minecraft:tall_grass".into(),
            Tag::Int(tall_grass_default as i32),
        );
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            ("states", Tag::List(states.clone())),
            ("defaults", Tag::Compound(defaults)),
        ]))
        .unwrap();
        let empty = Tag::compound([
            ("x", Tag::LongArray(vec![0])),
            ("y", Tag::LongArray(vec![0])),
            ("z", Tag::LongArray(vec![0])),
            ("occupied", Tag::ByteArray(vec![])),
            ("cube", Tag::Byte(0)),
            ("cube_axes", Tag::Byte(0)),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(vec![0; 3])),
        ]);
        let collision_tag = Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            ("states", Tag::List(states.clone())),
            ("shapes", Tag::List(vec![empty])),
            ("cached_shapes", Tag::IntArray(vec![0; states.len()])),
        ]);
        let collisions = CachedCollisionRegistry::from_nbt(&collision_tag, &registry).unwrap();
        let blocks = names
            .iter()
            .copied()
            .chain(["minecraft:pale_moss_carpet", "minecraft:tall_grass"])
            .map(|name| (name.into(), Tag::Byte(0)))
            .collect();
        let properties = BlockPropertiesRegistry::from_nbt(
            &Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                ("states", Tag::List(states)),
                ("blocks", Tag::Compound(blocks)),
                ("occlusion", collision_tag),
            ]),
            &collisions,
        )
        .unwrap();
        let providers =
            StateProviderBindings::new(&registry, BTreeSet::new(), &BTreeMap::new()).unwrap();
        let catalog = StateProviderCatalog::from_resources(&BTreeMap::new()).unwrap();
        let placement = BlockPlacementBindings::new(
            &registry,
            &properties,
            &BTreeSet::from(["minecraft:tall_grass".to_string()]),
            &BTreeSet::new(),
        )
        .unwrap();
        SimpleBlockFeature::decode(json, &providers, &catalog, &placement, depth, remaining)
    }

    #[test]
    fn tick_is_scheduled_after_a_refused_write() {
        // Vanilla places first, then schedules the candidate tick;
        // a refused write still reports success and queues the tick
        // (delay 1, candidate block), as the old block staying does
        // not turn the placement into a refusal.
        let mut world = World::default();
        let mut random = LegacyRandom::new(1);
        assert!(
            feature(true, "minecraft:stone")
                .place(&mut world, &mut random, [3, 64, -2])
                .unwrap()
        );
        assert_eq!(world.events, ["set", "tick"]);
        assert_eq!(world.tick, Some(([3, 64, -2], BlockStateId(1), 1)));

        let mut world = World::default();
        assert!(
            feature(false, "minecraft:stone")
                .place(&mut world, &mut random, [3, 64, -2])
                .unwrap()
        );
        assert_eq!(world.events, ["set"]);
        assert_eq!(world.tick, None);
    }

    #[test]
    fn refused_double_plant_schedules_no_tick() {
        // Regression: scheduling before placement queued a tick for
        // a double plant that then refused (cell above occupied)
        // and returned false without landing. Vanilla returns false
        // from that branch before any tick is scheduled.
        let mut world = World {
            above_occupied: true,
            ..World::default()
        };
        let mut random = LegacyRandom::new(1);
        assert!(
            !feature(true, "minecraft:tall_grass")
                .place(&mut world, &mut random, [3, 64, -2])
                .unwrap()
        );
        assert!(world.events.is_empty());
        assert_eq!(world.tick, None);
    }

    #[test]
    fn bom_duplicate_keys_and_null_schedule_tick_decode_like_the_owned_map() {
        // Regression: the public root rejected a BOM-carrying pack
        // file that the other worldgen roots accept, and the owned
        // field map copied the whole `to_place` subtree before the
        // provider decoder re-parsed it. The borrowed decode must
        // keep the owned map's semantics exactly: duplicate keys
        // resolve last-wins (stone, not air) and a `null`
        // `schedule_tick` reads as absent (no tick queued).
        let feature = feature_from_json(
            "\u{feff}{\"to_place\":{\"id\":\"minecraft:air\"},\
             \"to_place\":{\"id\":\"minecraft:stone\"},\
             \"schedule_tick\":null}",
        )
        .unwrap();
        let mut world = World::default();
        let mut random = LegacyRandom::new(1);
        assert!(feature.place(&mut world, &mut random, [3, 64, -2]).unwrap());
        assert_eq!(world.events, ["set"]);
        // Stone (1), not the first duplicate's air (0).
        assert_eq!(world.written, [BlockStateId(1)]);
        assert_eq!(world.tick, None);

        // Only one BOM is stripped: a doubled BOM stays invalid.
        assert!(
            feature_from_json(
                "\u{feff}\u{feff}{\"to_place\":{\"id\":\"minecraft:stone\"}}"
            )
            .is_err()
        );
    }

    #[test]
    fn escaped_keys_unknown_fields_and_null_last_duplicate_decode() {
        // Regression for the allocation-free field visitor that
        // replaced the `BTreeMap<String, &RawValue>` decode: keys
        // are classified in place, so a JSON-escaped key (which a
        // plain `&str` key cannot borrow) must still decode,
        // unknown nested fields are skipped, and a trailing duplicate
        // `null` overwrites an earlier value (last-wins), reading
        // as absent rather than keeping the first value.
        let feature = feature_from_json(
            r#"{"unknown":{"nested":[1,{"x":"y"}]},
                "to\u005fplace":{"id":"minecraft:stone"},
                "schedule\u005ftick":true,"schedule_tick":null}"#,
        )
        .unwrap();
        let mut world = World::default();
        let mut random = LegacyRandom::new(1);
        assert!(feature.place(&mut world, &mut random, [3, 64, -2]).unwrap());
        assert_eq!(world.events, ["set"]);
        assert_eq!(world.written, [BlockStateId(1)]);
        assert_eq!(world.tick, None);

        // A `null` last duplicate of `to_place` is a missing field,
        // and a non-object root stays invalid.
        assert!(
            feature_from_json(
                r#"{"to_place":{"id":"minecraft:stone"},"to_place":null}"#
            )
            .is_err()
        );
        assert!(feature_from_json("[]").is_err());
    }

    #[test]
    fn keys_classify_in_place_without_owning() {
        // Regression guard for classifying map keys during
        // deserialization instead of decoding them as `Cow<str>`
        // (which allocated a `String` for every key, escaped or
        // not): escaped keys must keep naming their field (the
        // decoder hands them over through `visit_str`, not
        // `visit_borrowed_str`), escaped unknown keys must stay
        // ignored, and a repeated field must keep its last value
        // whichever spelling each occurrence used.
        let mut random = LegacyRandom::new(1);
        let mut world = World::default();
        assert!(
            feature_from_json(
                r#"{"unk\u006eown":{"a":[1,2]},
                    "to_place":{"id":"minecraft:air"},
                    "to\u005fplace":{"id":"minecraft:stone"},
                    "schedule_tick":false,"schedule\u005ftick":true}"#
            )
            .unwrap()
            .place(&mut world, &mut random, [3, 64, -2])
            .unwrap()
        );
        // Stone (1), not the first duplicate's air (0), and the
        // escaped last `schedule_tick` wins, so the tick queues.
        assert_eq!(world.written, [BlockStateId(1)]);
        assert_eq!(world.events, ["set", "tick"]);

        // Near-miss names are unknown fields, not the codec
        // fields: with nothing else present the real field is
        // still missing and names itself, and a near-miss
        // `schedule_tick` does not queue a tick.
        assert!(matches!(
            feature_from_json(r#"{"to_place2":{"id":"minecraft:stone"}}"#),
            Err(DecodeError::Field("to_place"))
        ));
        let mut world = World::default();
        assert!(
            feature_from_json(
                r#"{"to_place":{"id":"minecraft:stone"},
                    "schedule_tick ":true}"#
            )
            .unwrap()
            .place(&mut world, &mut random, [3, 64, -2])
            .unwrap()
        );
        assert_eq!(world.events, ["set"]);
        assert_eq!(world.tick, None);
    }

    #[test]
    fn depth_work_guard_and_schedule_tick_fail_before_provider() {
        // Regression: `decode` had no depth/work guard (unlike the
        // sibling feature decoders), so an exhausted budget or
        // excessive depth scanned the whole object and only failed
        // inside the provider, and this node charged no budget.
        // The guard must reject before scanning, without charging.
        let json = r#"{"to_place":{"id":"minecraft:stone"}}"#;
        let mut remaining = 10;
        assert!(matches!(
            feature_from_json_budget(json, 129, &mut remaining),
            Err(DecodeError::Field("simple block depth or work"))
        ));
        assert_eq!(remaining, 10);
        let mut remaining = 0;
        assert!(matches!(
            feature_from_json_budget(json, 0, &mut remaining),
            Err(DecodeError::Field("simple block depth or work"))
        ));
        assert_eq!(remaining, 0);
        // One unit is charged for this node: a budget of 1 leaves
        // nothing for the provider and fails, a budget of 2 (this
        // node plus the provider) decodes.
        assert!(feature_from_json_budget(json, 0, &mut 1).is_err());
        assert!(feature_from_json_budget(json, 0, &mut 2).is_ok());

        // A malformed `schedule_tick` fails before the provider is
        // expanded: its JSON error is reported even when the
        // provider is invalid too, instead of the provider error
        // masking it after a full provider decode.
        assert!(matches!(
            feature_from_json(
                r#"{"to_place":{"id":"minecraft:no_such_block"},
                    "schedule_tick":"yes"}"#
            ),
            Err(DecodeError::Json(_))
        ));
    }

    #[test]
    fn schedule_tick_literal_fast_path_keeps_bool_semantics() {
        // Regression for matching the raw `true`/`false` literals
        // instead of running a `serde_json` bool parser per decode:
        // whitespace around the literal still decodes, and
        // non-boolean values (`1`, the string `"true"`) still fail
        // with the same JSON error rather than being accepted or
        // reported as a missing field.
        let mut random = LegacyRandom::new(1);
        let mut world = World::default();
        assert!(
            feature_from_json(
                "{\"to_place\":{\"id\":\"minecraft:stone\"},\
                 \"schedule_tick\": true }"
            )
            .unwrap()
            .place(&mut world, &mut random, [3, 64, -2])
            .unwrap()
        );
        assert_eq!(world.events, ["set", "tick"]);

        let mut world = World::default();
        assert!(
            feature_from_json(
                "{\"to_place\":{\"id\":\"minecraft:stone\"},\
                 \"schedule_tick\":\tfalse\n}"
            )
            .unwrap()
            .place(&mut world, &mut random, [3, 64, -2])
            .unwrap()
        );
        assert_eq!(world.events, ["set"]);
        assert_eq!(world.tick, None);

        for bad in ["1", "\"true\"", "[]"] {
            assert!(matches!(
                feature_from_json(&format!(
                    "{{\"to_place\":{{\"id\":\"minecraft:stone\"}},\
                     \"schedule_tick\":{bad}}}"
                )),
                Err(DecodeError::Json(_))
            ));
        }
    }

    #[test]
    fn duplicate_schedule_tick_last_wins_even_when_first_is_invalid() {
        // Regression: `schedule_tick` is captured as a raw value and
        // only the surviving duplicate is parsed, matching the owned
        // map's last-wins semantics. Parsing each occurrence as a
        // `bool` during the field scan would reject an invalid first
        // duplicate that a later valid one overwrites, and would
        // also accept-then-ignore a valid first value overwritten by
        // an invalid last one instead of reporting its JSON error.
        let mut random = LegacyRandom::new(1);
        let mut world = World::default();
        assert!(
            feature_from_json(
                r#"{"to_place":{"id":"minecraft:stone"},
                    "schedule_tick":"yes","schedule_tick":true}"#
            )
            .unwrap()
            .place(&mut world, &mut random, [3, 64, -2])
            .unwrap()
        );
        assert_eq!(world.events, ["set", "tick"]);

        assert!(matches!(
            feature_from_json(
                r#"{"to_place":{"id":"minecraft:stone"},
                    "schedule_tick":true,"schedule_tick":"yes"}"#
            ),
            Err(DecodeError::Json(_))
        ));
    }

    #[test]
    fn error_source_exposes_inner_cause() {
        // Regression: `SimpleBlockError` implemented `Error` with
        // no `source`, so the provider/placement/query cause was
        // unreachable through the standard error chain even though
        // `Display` forwarded its message.
        let err = SimpleBlockError::<std::convert::Infallible>::Query(
            PlacementQueryError::Unavailable,
        );
        let source = std::error::Error::source(&err).expect("inner cause");
        assert!(matches!(
            source.downcast_ref::<PlacementQueryError>(),
            Some(PlacementQueryError::Unavailable)
        ));
        assert_eq!(source.to_string(), err.to_string());
    }
}
