//! Optional block-behavior registries used by feature placement: physical
//! properties, face support, collision and survival rules. Loaded from the
//! bundle's `blocks/` directory (Java-exported, see crates/horizon-prepare).
//!
//! Bedrock harmonization: the copied Horizon loader is the live path
//! (`GeneratorData::load_with` -> `BlockBehavior::load`, feeding feature
//! decoration/placement and survival), but every name it hands downstream
//! is looked up exactly against canonical registry names
//! (`minecraft:tall_grass`). A Bedrock-spelled bundle may write those names
//! bare (`tall_grass`) or with an empty namespace (`:tall_grass`), which
//! previously failed the whole load as an unknown definition. Name-bearing
//! JSON (survival rule keys, `TagBelow:` tags, growing-plant head/body,
//! ignition odds, fence gates, double plants, mossy carpets) is therefore
//! canonicalised here, once, through the one
//! `horizon_core::identifier::Identifier` owner; foreign namespaces are
//! preserved, invalid or empty-path names are refused rather than guessed,
//! and two spellings of one name must agree or the bundle is rejected.
use super::generator::GeneratorError;
use crate::{
    block_collision::BlockCollisionRegistry,
    block_properties::BlockPropertiesRegistry,
    block_support::BlockSupportRegistry,
    block_survival::{BlockSurvivalRegistry, SurvivalDefinitions, SurvivalRule},
    collision::CachedCollisionRegistry,
    registry::{BlockRegistry, BlockStateId, BlockTableFile},
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    sync::Arc,
};

mod snapshot;

/// The bundle files this loader owns, in one place: the three NBT tables
/// plus the three JSON definition files. Presence of
/// `block-properties.nbt` is what makes the whole set required.
const BLOCK_PROPERTIES: &str = "block-properties.nbt";
const CACHED_COLLISION: &str = "cached-collision.nbt";
const CACHED_SUPPORT: &str = "cached-support.nbt";
const SURVIVAL_RULES: &str = "survival-rules.json";
const SURVIVAL_EXTRA: &str = "survival-extra-definitions.json";
const PLACEMENT: &str = "placement-definitions.json";
const FILES: [&str; 6] = [
    BLOCK_PROPERTIES,
    CACHED_COLLISION,
    CACHED_SUPPORT,
    SURVIVAL_RULES,
    SURVIVAL_EXTRA,
    PLACEMENT,
];

pub(super) struct BlockBehavior {
    pub(super) properties: BlockPropertiesRegistry<'static>,
    pub(super) support: Arc<BlockSupportRegistry<'static>>,
    pub(super) collision: Arc<BlockCollisionRegistry<'static>>,
    pub(super) survival: BlockSurvivalRegistry<'static>,
    pub(super) double_plants: BTreeSet<String>,
    pub(super) mossy_carpets: BTreeSet<String>,
}
fn resource(message: impl Into<String>) -> GeneratorError {
    GeneratorError::Resource(message.into())
}

/// One bundle name in canonical registry form (`tall_grass` and
/// `:tall_grass` both become `minecraft:tall_grass`; `custom:fern` stays
/// foreign). Invalid text and an empty path are bundle errors naming the
/// file and field, never a guessed vanilla name.
fn canonical_name(file: &str, field: &str, name: &str) -> Result<String, GeneratorError> {
    let id = horizon_core::identifier::Identifier::try_parse(name)
        .filter(|id| !id.path().is_empty())
        .ok_or_else(|| resource(format!("{file}: invalid {field} name {name:?}")))?;
    Ok(id.to_string())
}

/// Insert one canonicalised entry, refusing two spellings of the same name
/// that disagree (identical duplicates merge into the single owner).
fn insert_canonical<T: PartialEq>(
    map: &mut BTreeMap<String, T>,
    file: &str,
    field: &str,
    name: &str,
    value: T,
) -> Result<(), GeneratorError> {
    let name = canonical_name(file, field, name)?;
    match map.entry(name.clone()) {
        std::collections::btree_map::Entry::Vacant(entry) => {
            entry.insert(value);
            Ok(())
        }
        std::collections::btree_map::Entry::Occupied(entry) if *entry.get() == value => Ok(()),
        std::collections::btree_map::Entry::Occupied(_) => Err(resource(format!(
            "{file}: conflicting {field} definitions for {name}"
        ))),
    }
}

/// A required field of a JSON definition object; a missing field is a
/// bundle error naming the file, not a silent empty default.
fn field<'v>(value: &'v Value, file: &str, name: &str) -> Result<&'v Value, GeneratorError> {
    value
        .get(name)
        .ok_or_else(|| resource(format!("{file}: missing {name}")))
}

/// A JSON array of block names as a canonical set.
fn canonical_set(
    value: &Value,
    file: &str,
    field_name: &str,
) -> Result<BTreeSet<String>, GeneratorError> {
    let names: BTreeSet<String> = serde_json::from_value(value.clone())
        .map_err(|e| resource(format!("{file}: {field_name}: {e}")))?;
    names
        .iter()
        .map(|name| canonical_name(file, field_name, name))
        .collect()
}

/// Parse one JSON definition file's text. A UTF-8 BOM (Windows/Android
/// authored packs) is stripped; `serde_json` would reject the document.
fn parse_json(file: &str, text: &str) -> Result<Value, GeneratorError> {
    serde_json::from_str(text.strip_prefix('\u{feff}').unwrap_or(text))
        .map_err(|e| resource(format!("{file}: {e}")))
}

fn read_json(dir: &Path, file: &str) -> Result<Value, GeneratorError> {
    let text = fs::read_to_string(dir.join(file))
        .map_err(|e| resource(format!("{file}: {e}")))?;
    parse_json(file, &text)
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct GrowingPlantFamilyDefinition {
    head: String,
    body: String,
    direction: String,
    #[serde(default)]
    kelp: bool,
}

fn rule(value: &Value) -> Result<Option<SurvivalRule>, GeneratorError> {
    use SurvivalRule::*;
    let Some(name) = value.as_str() else {
        let Ok(family) = serde_json::from_value::<GrowingPlantFamilyDefinition>(value.clone())
        else {
            return Ok(None);
        };
        let direction = match family.direction.as_str() {
            "up" => horizon_core::geometry::Direction::Up,
            "down" => horizon_core::geometry::Direction::Down,
            _ => return Ok(None),
        };
        return Ok(Some(GrowingPlantFamily {
            head: canonical_name(SURVIVAL_RULES, "growing plant head", &family.head)?,
            body: canonical_name(SURVIVAL_RULES, "growing plant body", &family.body)?,
            direction,
            kelp: family.kelp,
        }));
    };
    if let Some(tag) = name.strip_prefix("TagBelow:") {
        // Tag references may carry the `#` spelling; the stored tag name
        // downstream is the canonical identifier without it.
        let tag = canonical_name(
            SURVIVAL_RULES,
            "TagBelow tag",
            tag.strip_prefix('#').unwrap_or(tag),
        )?;
        return Ok(Some(TagBelow(tag)));
    }
    Ok(Some(match name {
        "CactusFlower" => CactusFlower,
        "Seagrass" => Seagrass,
        "BubbleColumn" => BubbleColumn,
        "RedstoneWire" => RedstoneWire,
        "DoublePlant" => DoublePlant,
        "Door" => Door,
        "BigDripleaf" => BigDripleaf,
        "BigDripleafStem" => BigDripleafStem,
        "Farmland" => Farmland,
        "Cocoa" => Cocoa,
        "Crop" => Crop,
        "GrowingPlant" => GrowingPlant,
        "MangrovePropagule" => MangrovePropagule,
        "Speleothem" => Speleothem,
        "Scaffolding" => Scaffolding,
        "PistonHead" => PistonHead,
        "ChorusPlant" => ChorusPlant,
        "ChorusFlower" => ChorusFlower,
        "PitcherCrop" => PitcherCrop,
        "Multiface" => Multiface,
        "Vine" => Vine,
        "HangingMoss" => HangingMoss,
        "SnowLayer" => SnowLayer,
        "SeaPickle" => SeaPickle,
        "Fire" => Fire,
        "Cactus" => Cactus,
        "Path" => Path,
        "Mushroom" => Mushroom,
        "Bell" => Bell,
        "SugarCane" => SugarCane,
        "LilyPad" => LilyPad,
        "Frogspawn" => Frogspawn,
        "SporeBlossom" => SporeBlossom,
        "SmallDripleaf" => SmallDripleaf,
        "TallSeagrass" => TallSeagrass,
        "Always" => Always,
        "SolidBelow" => SolidBelow,
        "SolidBehind" => SolidBehind,
        "NonAirBelow" => NonAirBelow,
        "MossCarpet" => MossCarpet,
        "CenterBelow" => CenterBelow,
        "Lantern" => Lantern,
        "FullAbove" => FullAbove,
        "FullBehind" => FullBehind,
        "RigidOrCenterBelow" => RigidOrCenterBelow,
        "RigidBelow" => RigidBelow,
        "FullBelow" => FullBelow,
        "CenterAbove" => CenterAbove,
        "FaceAttached" => FaceAttached,
        "SupportsBamboo" => SupportsBamboo,
        _ => return Ok(None),
    }))
}

/// The survival rules object as canonical block name -> rule, merging
/// identical duplicate spellings and refusing conflicting ones.
fn survival_rules(value: &Value) -> Result<BTreeMap<String, SurvivalRule>, GeneratorError> {
    let object = value
        .as_object()
        .ok_or_else(|| resource(format!("{SURVIVAL_RULES}: expected an object")))?;
    let mut rules = BTreeMap::new();
    for (name, value) in object {
        let rule = rule(value)?.ok_or_else(|| {
            resource(format!("{SURVIVAL_RULES}: unknown survival rule {value}"))
        })?;
        insert_canonical(&mut rules, SURVIVAL_RULES, "survival rule", name, rule)?;
    }
    Ok(rules)
}
/// The three block tables from their files: the support table on a thread of
/// its own while the collision and property tables (which need the
/// collisions) read on this one.
fn read_tables(
    dir: &Path,
    registry: &'static BlockRegistry,
) -> Result<snapshot::Tables, GeneratorError> {
    let read = |name: &str| -> Result<BlockTableFile<'static>, GeneratorError> {
        BlockTableFile::open(&dir.join(name), registry)
            .map_err(|e| resource(format!("{name}: {e}")))
    };
    std::thread::scope(|scope| {
        let support = scope.spawn(|| -> Result<_, GeneratorError> {
            Ok(BlockSupportRegistry::from_table(
                read(CACHED_SUPPORT)?.table("support")?,
            )?)
        });
        let collisions = CachedCollisionRegistry::from_collision_table(
            read(CACHED_COLLISION)?.table("collision")?,
        )?;
        let properties = BlockPropertiesRegistry::from_table(
            read(BLOCK_PROPERTIES)?.table("block property")?,
            &collisions,
        )?;
        let support = support
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))?;
        Ok((collisions, properties, Arc::new(support)))
    })
}

impl BlockBehavior {
    /// Files: `block-properties.nbt`, `cached-collision.nbt`,
    /// `cached-support.nbt`, `survival-rules.json`,
    /// `survival-extra-definitions.json` and `placement-definitions.json`.
    /// `asks_their_ground` is the block behaviours' answer to which templates ask the
    /// ground they stand on (`Behaviours::states_asking_their_ground`), empty without them.
    pub(super) fn load(
        dir: &Path,
        registry: &'static BlockRegistry,
        tags: &BTreeMap<String, Vec<String>>,
        fluid_tags: &BTreeMap<String, Vec<String>>,
        asks_their_ground: BTreeSet<BlockStateId>,
    ) -> Result<Option<Self>, GeneratorError> {
        if !dir.join(BLOCK_PROPERTIES).exists() {
            return Ok(None);
        }
        // The set is all-or-nothing once present: refuse a partial bundle
        // up front instead of after reading the multi-megabyte tables.
        let missing: Vec<&str> = FILES
            .iter()
            .copied()
            .filter(|name| !dir.join(name).exists())
            .collect();
        if !missing.is_empty() {
            return Err(resource(format!(
                "blocks: missing {}",
                missing.join(", ")
            )));
        }
        let (collisions, properties, support) = match snapshot::read(dir, registry) {
            Some(tables) => tables,
            None => {
                let tables = read_tables(dir, registry)?;
                snapshot::store(dir, registry, &tables);
                tables
            }
        };
        let collision = Arc::new(BlockCollisionRegistry::new(Arc::new(collisions))?);
        let rules = survival_rules(&read_json(dir, SURVIVAL_RULES)?)?;
        let extra = read_json(dir, SURVIVAL_EXTRA)?;
        let ignition: BTreeMap<String, i32> =
            serde_json::from_value(field(&extra, SURVIVAL_EXTRA, "ignition_odds")?.clone())
                .map_err(|e| resource(format!("{SURVIVAL_EXTRA}: ignition_odds: {e}")))?;
        let mut ignition_odds = BTreeMap::new();
        for (name, odds) in ignition {
            insert_canonical(
                &mut ignition_odds,
                SURVIVAL_EXTRA,
                "ignition_odds",
                &name,
                odds,
            )?;
        }
        let definitions = SurvivalDefinitions {
            rules,
            ignition_odds,
            fence_gates: canonical_set(
                field(&extra, SURVIVAL_EXTRA, "fence_gates")?,
                SURVIVAL_EXTRA,
                "fence_gates",
            )?,
        };
        let survival = BlockSurvivalRegistry::new(
            registry,
            &properties,
            support.clone(),
            collision.clone(),
            &definitions,
            tags,
            fluid_tags,
            asks_their_ground,
        )?;
        let placement = read_json(dir, PLACEMENT)?;
        Ok(Some(Self {
            double_plants: canonical_set(
                field(&placement, PLACEMENT, "double_plants")?,
                PLACEMENT,
                "double_plants",
            )?,
            mossy_carpets: canonical_set(
                field(&placement, PLACEMENT, "mossy_carpets")?,
                PLACEMENT,
                "mossy_carpets",
            )?,
            properties,
            support,
            collision,
            survival,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn bedrock_spellings_canonicalise_foreign_names_stay() {
        for spelling in ["tall_grass", ":tall_grass", "minecraft:tall_grass"] {
            assert_eq!(
                canonical_name(PLACEMENT, "double_plants", spelling).unwrap(),
                "minecraft:tall_grass"
            );
        }
        assert_eq!(
            canonical_name(PLACEMENT, "double_plants", "custom:fern").unwrap(),
            "custom:fern"
        );
        for invalid in ["", "minecraft:", "Tall Grass", "a:b:c"] {
            assert!(
                canonical_name(PLACEMENT, "double_plants", invalid).is_err(),
                "{invalid:?} must be refused, not guessed"
            );
        }
    }

    #[test]
    fn survival_rules_merge_spellings_and_refuse_conflicts() {
        let rules = survival_rules(&json!({
            "snow": "SnowLayer",
            ":torch": "CenterBelow",
            "minecraft:torch": "CenterBelow",
            "soul_torch": "TagBelow:#supports_vegetation",
            "kelp": {"head": "kelp", "body": ":kelp_plant", "direction": "up", "kelp": true},
        }))
        .unwrap();
        assert_eq!(rules["minecraft:snow"], SurvivalRule::SnowLayer);
        assert_eq!(rules["minecraft:torch"], SurvivalRule::CenterBelow);
        assert_eq!(
            rules["minecraft:soul_torch"],
            SurvivalRule::TagBelow("minecraft:supports_vegetation".to_owned())
        );
        assert_eq!(
            rules["minecraft:kelp"],
            SurvivalRule::GrowingPlantFamily {
                head: "minecraft:kelp".to_owned(),
                body: "minecraft:kelp_plant".to_owned(),
                direction: horizon_core::geometry::Direction::Up,
                kelp: true,
            }
        );
        assert!(survival_rules(&json!({
            "torch": "CenterBelow",
            "minecraft:torch": "Always",
        }))
        .is_err());
        assert!(survival_rules(&json!({"torch": "NoSuchRule"})).is_err());
        assert!(survival_rules(&json!(["torch"])).is_err());
    }

    #[test]
    fn sets_and_json_boundary() {
        let set = canonical_set(
            &json!(["tall_grass", ":tall_grass", "custom:fern"]),
            PLACEMENT,
            "double_plants",
        )
        .unwrap();
        assert_eq!(
            set,
            BTreeSet::from([
                "custom:fern".to_owned(),
                "minecraft:tall_grass".to_owned()
            ])
        );
        assert!(canonical_set(&json!(["Bad Name"]), PLACEMENT, "double_plants").is_err());
        // BOM-authored packs parse; missing fields are named bundle errors.
        let value = parse_json(PLACEMENT, "\u{feff}{\"double_plants\":[]}").unwrap();
        assert!(field(&value, PLACEMENT, "double_plants").is_ok());
        assert!(field(&value, PLACEMENT, "mossy_carpets").is_err());
        assert!(parse_json(PLACEMENT, "{").is_err());
    }

    #[test]
    fn swapped_interaction_file_is_not_published_as_collision() {
        use horizon_core::nbt::{Limits, NamedTag, Tag, write_named};

        // One-state registry, leaked like the production loader's.
        let names = ["minecraft:air"];
        let registry: &'static BlockRegistry = Box::leak(Box::new(
            BlockRegistry::from_nbt(&Tag::compound([
                ("DataVersion", Tag::Int(crate::DATA_VERSION)),
                (
                    "states",
                    Tag::List(names.iter().map(|n| Tag::String((*n).into())).collect()),
                ),
                (
                    "defaults",
                    Tag::compound(
                        names
                            .iter()
                            .enumerate()
                            .map(|(id, name)| (*name, Tag::Int(id as i32))),
                    ),
                ),
            ]))
            .unwrap(),
        ));
        let states = (0..registry.len() as u32)
            .map(|id| registry.state(BlockStateId(id)).unwrap().to_nbt())
            .collect();
        // A well-formed interaction shape table in the collision file's
        // place: the shared parser alone would publish its shapes as
        // collision, so the production route must refuse it by kind.
        let table = Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            ("kind", Tag::String("interaction".into())),
            ("states", Tag::List(states)),
            ("shapes", Tag::List(Vec::new())),
            ("cached_shapes", Tag::IntArray(vec![-1])),
        ]);
        let dir = std::env::temp_dir().join(format!(
            "velors-generator-blocks-swapped-collision-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let bytes = write_named(
            &NamedTag {
                name: "".into(),
                tag: table,
            },
            Limits::tables(),
        )
        .unwrap();
        fs::write(dir.join(CACHED_COLLISION), bytes).unwrap();
        let error = read_tables(&dir, registry)
            .err()
            .expect("a swapped interaction table must not load as collision");
        let _ = fs::remove_dir_all(&dir);
        assert!(
            error.to_string().contains("not a collision shape table"),
            "swapped interaction table must fail the collision kind check, got: {error}"
        );
    }
}
