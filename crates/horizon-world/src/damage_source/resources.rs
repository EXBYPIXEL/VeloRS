//! DamageType.DIRECT_CODEC resources and TagLoader's world pack stack.
//!
//! Horizon copy, harmonized for Bedrock at the resource boundary: namespace
//! discovery delegates to `json_folder::namespaces` (so a namespace held only
//! in the prepared `horizon-data.bin` is read, not just namespaces with a
//! folder on disk), ids are canonicalized once here (bare/empty-namespace,
//! padded or upper-case spellings from Windows/Android-authored packs name
//! the same `minecraft:` id, with the canonical spelling winning over an
//! alias), and JSON parsing delegates to `json_file` (a UTF-8 BOM does not
//! reject the catalog, exported tags or a definition). Live through
//! `Catalog::load` from loot/enchantment/component loads; the resolved
//! definitions/tags are the output those loads bind.
use super::{Catalog, DamageTypeId, Definition, Scaling, invalid, string};
use crate::{
    loot::PackOverlay,
    worldgen::tags::{TagDefinitions, identifier},
};
use serde_json::Value;
use std::{collections::BTreeMap, io, path::Path};
// The `tests` submodule reads its fixtures through this import.
#[cfg(test)]
use std::fs;

/// The canonical id `id` names, or `None` when it names no resource: a
/// bare or empty-namespace id is `minecraft`'s, surrounding whitespace and
/// upper-case letters (Windows/Android-authored packs) fold away, and the
/// result must satisfy Horizon's `Identifier` charset with a non-empty
/// path. This is the one owner of that rule for damage resources; root
/// files, exported tags and overlay entries all resolve through it, so an
/// alias can never sit beside the canonical id it names.
fn canonical_id(id: &str) -> Option<String> {
    let id = id.trim().to_ascii_lowercase();
    let (namespace, path) = match id.split_once(':') {
        Some((namespace, path)) => (namespace.trim(), path.trim()),
        None => ("", id.as_str()),
    };
    let namespace = if namespace.is_empty() {
        "minecraft"
    } else {
        namespace
    };
    (!path.is_empty()
        && horizon_core::identifier::Identifier::is_valid_namespace(namespace)
        && horizon_core::identifier::Identifier::is_valid_path(path))
    .then(|| format!("{namespace}:{path}"))
}

/// The resource root's files of one damage registry kind, in every
/// namespace, keyed by canonical id. `json_folder` also reads prepared
/// vanilla files from horizon-data.bin.
pub fn resource_files(root: &Path, kind: &str) -> io::Result<BTreeMap<String, Vec<u8>>> {
    // Namespace discovery is `json_folder`'s: it lists the namespaces on
    // disk and those a prepared root holds only in `horizon-data.bin`.
    // Listing `data/` locally here missed the prepared-only namespaces
    // (and minted lossy ids for non-UTF-8 folder names).
    let mut found: Vec<(bool, String, Vec<u8>)> = Vec::new();
    for ns in crate::json_folder::namespaces(&root.join("data")) {
        let folder = match crate::json_folder::read(&root.join("data").join(&ns).join(kind)) {
            Ok(folder) => folder,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        for file in &folder.files {
            let raw = format!("{ns}:{}", file.name);
            // A structurally or charset-invalid id names no resource and
            // selects nothing, instead of failing the whole load later.
            if let Some(id) = canonical_id(&raw) {
                found.push((raw == id, id, file.bytes()?.to_vec()));
            }
        }
    }
    // When two files canonicalize to one id, the file already at the
    // canonical path is the selected resource and the alias never
    // uncovers it -- not even when the canonical file is malformed
    // (selected-but-rejected stays absent downstream).
    let mut files = BTreeMap::new();
    for canonical_pass in [false, true] {
        for (canonical, id, bytes) in &found {
            if *canonical == canonical_pass {
                files.insert(id.clone(), bytes.clone());
            }
        }
    }
    Ok(files)
}

/// TagLoader.loadTagsForExistingRegistries: resources resolve against the
/// supplied frozen registry. A missing required entry invalidates its tag;
/// unrelated tags survive, while optional missing entries are ignored.
pub fn resource_tags<T: Clone + Ord>(
    root: &Path,
    overlay: &PackOverlay<'_>,
    lookup: impl FnMut(&str, bool) -> Option<T>,
) -> io::Result<BTreeMap<String, Vec<T>>> {
    let mut files: BTreeMap<String, Vec<Vec<u8>>> = BTreeMap::new();
    let exported = root.join("damage-tags.json");
    if exported.exists() {
        let value: Value = crate::json_file::read(&exported)?;
        let exported_tags = value
            .as_object()
            .ok_or_else(|| invalid("expected damage tags"))?;
        // As with overlay entries below, an alias layer applies before
        // the canonical spelling's, so the canonical entry wins a
        // `replace`/`remove` instead of object key order deciding (a
        // bare `no_impact` sorts after `minecraft:no_impact`).
        for canonical_pass in [false, true] {
            for (raw_id, json) in exported_tags {
                let Some(id) = canonical_id(raw_id) else {
                    continue;
                };
                if (raw_id == &id) != canonical_pass {
                    continue;
                }
                files
                    .entry(id)
                    .or_default()
                    .push(string(json)?.as_bytes().to_vec());
            }
        }
    }
    for (id, bytes) in resource_files(root, "tags/damage_type")? {
        files.entry(id).or_default().push(bytes);
    }
    // A pack's filter hides the root's own tag files, the exported ones too.
    files.retain(|id, _| !overlay.hides_id("tags/damage_type", id));
    // Overlay tag ids resolve through the same canonical owner: an alias
    // entry's layers apply before the canonical entry's, and an id naming
    // no resource selects nothing.
    let overlay_tags: Vec<(String, &Vec<Vec<u8>>)> = overlay.tag_kind("damage_type").collect();
    for canonical_pass in [false, true] {
        for (raw_id, versions) in &overlay_tags {
            let Some(id) = canonical_id(raw_id) else {
                continue;
            };
            if (raw_id == &id) != canonical_pass {
                continue;
            }
            files
                .entry(id)
                .or_default()
                .extend(versions.iter().cloned());
        }
    }
    // ResourceManager lists stacks in Identifier file order (path first,
    // namespace second). Insertion order matters when tag cycles are pruned.
    let mut files: Vec<_> = files.into_iter().collect();
    files.sort_by_cached_key(|(id, _)| {
        let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
        (format!("{path}.json"), ns.to_owned())
    });
    let mut tags = TagDefinitions::default();
    for (id, versions) in files {
        for bytes in versions {
            let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
            let result = std::str::from_utf8(bytes)
                .map_err(|e| e.to_string())
                .and_then(|text| {
                    tags.apply_json(&id, "pack", text)
                        .map_err(|e| e.to_string())
                });
            if let Err(e) = result {
                log::warn!("Horizon: damage tag {id} is not read: {e}");
            }
        }
    }
    let built = tags.build(lookup).map_err(|e| invalid(e.to_string()))?;
    for id in built.missing.keys() {
        log::warn!("Horizon: damage tag {id} has unresolved required entries");
    }
    Ok(built.tags)
}

impl Definition {
    /// DamageType.DIRECT_CODEC with NbtOps: float exhaustion, and optional
    /// fields omitted at their codec defaults. FloatTag.valueOf shares ZERO
    /// for either sign of zero; the resident definition still keeps its bits.
    pub fn to_nbt(&self) -> horizon_core::nbt::Tag {
        use horizon_core::nbt::Tag;
        let mut fields = vec![
            ("message_id", Tag::String(self.message_id.as_str().into())),
            ("scaling", Tag::String(self.scaling.name().into())),
            (
                "exhaustion",
                Tag::Float(if self.exhaustion == 0.0 {
                    0
                } else {
                    self.exhaustion.to_bits()
                }),
            ),
        ];
        if self.effects != "hurt" {
            fields.push(("effects", Tag::String(self.effects.as_str().into())));
        }
        if self.death_message_type != "default" {
            fields.push((
                "death_message_type",
                Tag::String(self.death_message_type.as_str().into()),
            ));
        }
        Tag::compound(fields)
    }

    /// DamageType.DIRECT_CODEC: three required fields, two optional enums.
    pub fn from_json(name: &str, bytes: &[u8]) -> io::Result<Self> {
        let value: BTreeMap<String, &serde_json::value::RawValue> =
            crate::json_file::parse(Path::new(name), bytes)?;
        let text = |key: &str, default: Option<&str>| -> io::Result<String> {
            // A present `null` is not an omitted optional field: the
            // codec decodes it as a string and refuses the definition,
            // instead of silently taking the default.
            match value.get(key) {
                Some(v) => serde_json::from_str(v.get()).map_err(|e| invalid(e.to_string())),
                None => default
                    .map(str::to_owned)
                    .ok_or_else(|| invalid(format!("missing damage {key}"))),
            }
        };
        if identifier(name).map_err(|e| invalid(e.to_string()))? != name {
            return Err(invalid("noncanonical damage type"));
        }
        let scaling = match text("scaling", None)?.as_str() {
            "never" => Scaling::Never,
            "when_caused_by_living_non_player" => Scaling::LivingNonPlayer,
            "always" => Scaling::Always,
            _ => return Err(invalid("unknown damage scaling")),
        };
        let effects = text("effects", Some("hurt"))?;
        if ![
            "hurt", "thorns", "drowning", "burning", "poking", "freezing",
        ]
        .contains(&effects.as_str())
        {
            return Err(invalid("unknown damage effects"));
        }
        let death = text("death_message_type", Some("default"))?;
        if !["default", "fall_variants", "intentional_game_design"].contains(&death.as_str()) {
            return Err(invalid("unknown death message type"));
        }
        Ok(Self {
            name: name.into(),
            message_id: text("message_id", None)?,
            // JsonOps parses directly to float; an intermediate f64 can
            // round the other way at a float's halfway boundary.
            exhaustion: value
                .get("exhaustion")
                .ok_or_else(|| invalid("missing damage exhaustion"))?
                .get()
                .parse::<f32>()
                .map_err(|_| invalid("expected damage exhaustion"))?,
            scaling,
            effects,
            death_message_type: death,
        })
    }
}

impl Catalog {
    /// The exported vanilla definitions plus ordinary resource-root and
    /// enabled world-pack files. No definition is published on codec failure.
    pub fn load(root: &Path, overlay: &PackOverlay<'_>) -> io::Result<Self> {
        let catalog: Value = crate::json_file::read(&root.join("damage-catalog.json"))?;
        // Resolve tags only after custom definitions have joined the registry.
        Self::from_json(&catalog, &serde_json::json!({}))?.with_packs(root, overlay)
    }

    /// Names in a resolved tag, independently of local or network indices.
    pub fn tag_members(&self, tag: &str) -> impl Iterator<Item = &str> {
        self.tags
            .get(tag)
            .into_iter()
            .flatten()
            .map(|id| self.definitions[id.0].name.as_str())
    }

    /// RegistryDataLoader's world-load snapshot. Existing local definition
    /// indices stay stable; new names append in sorted order. Wire IDs remain
    /// the separately synchronized registry's, looked up by name.
    pub fn with_packs(&self, root: &Path, overlay: &PackOverlay<'_>) -> io::Result<Self> {
        let mut files = resource_files(root, "damage_type")?;
        // A pack's filter hides the root's own definition files, exactly
        // as it hides the root's tag files in `resource_tags`; overlay
        // files added below are the packs' own and survive their filter.
        files.retain(|id, _| !overlay.hides_id("damage_type", id));
        // Overlay ids resolve through the canonical owner, aliases first
        // and the canonical spelling last, so the canonical winner (or
        // its malformed/condition-rejected absence) is selected
        // regardless of overlay slice order. An entry with no versions
        // carries no pack file and selects nothing; an id naming no
        // resource likewise.
        let overlay_files: Vec<(&str, &Vec<Vec<u8>>)> = overlay.kind("damage_type").collect();
        for canonical_pass in [false, true] {
            for (raw_id, versions) in &overlay_files {
                if versions.is_empty() {
                    continue;
                }
                let Some(id) = canonical_id(raw_id) else {
                    continue;
                };
                if (*raw_id == id) != canonical_pass {
                    continue;
                }
                files.insert(id, PackOverlay::top(versions).to_vec());
            }
        }
        let mut catalog = self.clone();
        // The export is the lowest resource layer too: a filter hiding
        // a definition's root file must not leave its exported
        // definition standing when no pack file replaces it (the same
        // rule the condition-rejected branch below applies).
        catalog
            .ids
            .retain(|id, _| files.contains_key(id) || !overlay.hides_id("damage_type", id));
        for (id, bytes) in files {
            let value: Value = crate::json_file::parse(Path::new(&id), &bytes)?;
            if !overlay.conditions.allows_id(&value, "damage_type", &id) {
                // The export is the lowest resource layer too: omitting a
                // winning file must not uncover its exported definition.
                catalog.ids.remove(&id);
                continue;
            }
            let definition = Definition::from_json(&id, &bytes)
                .map_err(|e| invalid(format!("damage type {id}: {e}")))?;
            match catalog.ids.get(&id) {
                Some(index) => catalog.definitions[index.0] = definition,
                None => {
                    catalog
                        .ids
                        .insert(id, DamageTypeId(catalog.definitions.len()));
                    catalog.definitions.push(definition);
                }
            }
        }
        catalog.reload_tags(root, overlay)
    }

    /// MinecraftServer.reloadResources retains the frozen damage registry;
    /// only tags change, including when a pack containing a type is disabled.
    pub fn reload_tags(&self, root: &Path, overlay: &PackOverlay<'_>) -> io::Result<Self> {
        let mut catalog = self.clone();
        catalog.tags = resource_tags(root, overlay, |id, _| catalog.ids.get(id).copied())?
            .into_iter()
            .map(|(id, values)| (id, values.into_iter().collect()))
            .collect();
        Ok(catalog)
    }
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;

    #[test]
    fn canonical_ids_fold_bedrock_spellings_and_refuse_non_resources() {
        assert_eq!(canonical_id("fall").as_deref(), Some("minecraft:fall"));
        assert_eq!(canonical_id(":fall").as_deref(), Some("minecraft:fall"));
        assert_eq!(
            canonical_id(" Minecraft:Fall ").as_deref(),
            Some("minecraft:fall")
        );
        assert_eq!(canonical_id("demo:hot/air").as_deref(), Some("demo:hot/air"));
        assert_eq!(canonical_id("minecraft:"), None);
        assert_eq!(canonical_id("minecraft:fall!"), None);
        assert_eq!(canonical_id("mine$craft:fall"), None);
        assert_eq!(canonical_id("..:fall"), None);
        assert_eq!(canonical_id("a:b:c"), None);
    }

    #[test]
    fn a_bom_definition_still_decodes() {
        let bytes = b"\xef\xbb\xbf{\"message_id\":\"fall\",\"scaling\":\"never\",\"exhaustion\":0.125}";
        let definition = Definition::from_json("minecraft:fall", bytes).unwrap();
        assert_eq!(definition.message_id, "fall");
        assert_eq!(definition.exhaustion, 0.125);
    }

    #[test]
    fn a_null_optional_field_is_refused_not_defaulted() {
        for bytes in [
            &br#"{"message_id":"fall","scaling":"never","exhaustion":0,"effects":null}"#[..],
            &br#"{"message_id":"fall","scaling":"never","exhaustion":0,"death_message_type":null}"#[..],
            &br#"{"message_id":null,"scaling":"never","exhaustion":0}"#[..],
        ] {
            assert!(Definition::from_json("minecraft:fall", bytes).is_err());
        }
    }

    #[test]
    fn a_pack_filter_hides_the_exported_definition_but_not_a_pack_file() {
        let catalog = Catalog::from_json(
            &serde_json::json!({
                "data_version": crate::DATA_VERSION,
                "types": [{
                    "id": "minecraft:fall", "message_id": "fall",
                    "exhaustion": "00000000", "scaling": "never",
                    "effects": "hurt", "death_message_type": "default"
                }]
            }),
            &serde_json::json!({}),
        )
        .unwrap();
        let filter = crate::pack_filter::PackFilter::from_meta(
            "file/test",
            &serde_json::json!({"filter":{"block":[{"path":"^damage_type/fall"}]}}),
        )
        .unwrap();
        let hidden = [filter];
        let root = std::env::temp_dir().join(format!(
            "horizon-damage-filter-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let filtered = catalog
            .with_packs(
                &root,
                &PackOverlay {
                    hidden: &hidden,
                    ..PackOverlay::NONE
                },
            )
            .unwrap();
        assert!(filtered.id("minecraft:fall").is_none());
        // The pack's own file for the id is above its filter and loads.
        let files = vec![(
            "damage_type/minecraft:fall".to_owned(),
            vec![br#"{"message_id":"pack_fall","scaling":"never","exhaustion":0}"#.to_vec()],
        )];
        let packed = catalog
            .with_packs(
                &root,
                &PackOverlay {
                    files: &files,
                    hidden: &hidden,
                    ..PackOverlay::NONE
                },
            )
            .unwrap();
        assert_eq!(
            packed
                .definition(packed.id("minecraft:fall").unwrap())
                .unwrap()
                .message_id,
            "pack_fall"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_canonical_exported_tag_applies_after_its_bare_alias() {
        let root = std::env::temp_dir().join(format!(
            "horizon-damage-exported-tag-alias-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        // The bare alias sorts after the canonical id, so key order
        // alone would let its `replace` wipe the canonical layer.
        std::fs::write(
            root.join("damage-tags.json"),
            serde_json::json!({
                "minecraft:no_impact": "{\"values\":[\"minecraft:fall\"]}",
                "no_impact": "{\"replace\":true,\"values\":[\"minecraft:starve\"]}"
            })
            .to_string(),
        )
        .unwrap();
        let tags =
            resource_tags(&root, &PackOverlay::NONE, |id, _| Some(id.to_owned())).unwrap();
        assert_eq!(
            tags["minecraft:no_impact"],
            ["minecraft:starve", "minecraft:fall"]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_canonical_root_file_wins_over_its_alias() {
        let root = std::env::temp_dir().join(format!(
            "horizon-damage-canonical-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        for (dir, body) in [
            ("data/Minecraft/damage_type", "alias"),
            ("data/minecraft/damage_type", "canonical"),
        ] {
            let dir = root.join(dir);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("fall.json"), body).unwrap();
        }
        let files = resource_files(&root, "damage_type").unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files["minecraft:fall"], b"canonical");
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod tests;
