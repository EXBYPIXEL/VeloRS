//! `PalettedPermutations` atlas sources: sprites such as
//! `trims/items/boots_trim_quartz` are the base texture with its colours
//! swapped through a palette pair (`PaletteMapping`), not files of their own.
use serde_json::Value;
use std::borrow::Cow;
use std::collections::BTreeMap;

/// One `minecraft:paletted_permutations` source of an atlas definition.
#[derive(Clone, Debug)]
pub struct PalettedPermutations {
    /// Base sprite names (`minecraft:trims/items/boots_trim`).
    pub textures: Vec<String>,
    /// The key palette (`minecraft:trim_base`).
    pub palette_key: String,
    /// Suffix to target palette (`quartz` → `minecraft:trim/quartz`).
    pub permutations: BTreeMap<String, String>,
    pub separator: String,
}

/// A permuted sprite: its base texture and the palette pair to apply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Permutation<'a> {
    pub base: &'a str,
    pub palette_key: &'a str,
    pub palette: &'a str,
}

fn qualified(id: &str) -> String {
    if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    }
}

impl PalettedPermutations {
    /// The `paletted_permutations` sources of an atlas JSON (`atlases/items.json`).
    pub fn from_atlas(atlas: &str) -> Vec<Self> {
        let Ok(json) = serde_json::from_str::<Value>(atlas) else {
            return Vec::new();
        };
        // Borrow the sources instead of deep-cloning the whole array
        // (every source of the atlas, paletted or not) just to read it.
        let Some(sources) = json.get("sources").and_then(Value::as_array) else {
            return Vec::new();
        };
        sources
            .iter()
            .filter(|s| {
                // Same acceptance as `qualified(..) == "minecraft:.."`,
                // without allocating a String per source.
                matches!(
                    s.get("type").and_then(Value::as_str),
                    Some("paletted_permutations" | "minecraft:paletted_permutations")
                )
            })
            .filter_map(|s| {
                // A malformed entry rejects the whole source (as the
                // vanilla codec does); silently dropping it would apply
                // a truncated texture/permutation set instead.
                Some(Self {
                    textures: s
                        .get("textures")?
                        .as_array()?
                        .iter()
                        .map(|v| v.as_str().map(qualified))
                        .collect::<Option<Vec<_>>>()?,
                    palette_key: qualified(s.get("palette_key")?.as_str()?),
                    permutations: s
                        .get("permutations")?
                        .as_object()?
                        .iter()
                        .map(|(k, v)| v.as_str().map(|v| (k.clone(), qualified(v))))
                        .collect::<Option<BTreeMap<_, _>>>()?,
                    separator: match s.get("separator") {
                        None => "_".to_owned(),
                        Some(v) => v.as_str()?.to_owned(),
                    },
                })
            })
            .collect()
    }
    /// The permutation that produces `sprite` (`withSuffix(separator + key)`).
    pub fn find(&self, sprite: &str) -> Option<Permutation<'_>> {
        // Already-qualified sprites (the common case) need no allocation.
        let sprite: Cow<'_, str> = if sprite.contains(':') {
            Cow::Borrowed(sprite)
        } else {
            Cow::Owned(format!("minecraft:{sprite}"))
        };
        self.textures.iter().find_map(|base| {
            let suffix = sprite
                .strip_prefix(base.as_str())?
                .strip_prefix(self.separator.as_str())?;
            Some(Permutation {
                base,
                palette_key: &self.palette_key,
                palette: self.permutations.get(suffix)?,
            })
        })
    }
}

/// `PaletteMapping.create(key, target).apply` over ARGB pixels; the palettes
/// are the pixels of their images in reading order (`Palette.from`).
pub fn apply_palette(pixels: &mut [u32], key: &[u32], target: &[u32]) -> Option<()> {
    if key.len() != target.len() {
        return None;
    }
    let mut map = BTreeMap::new();
    for (&k, &t) in key.iter().zip(target) {
        if k >> 24 != 0 {
            map.insert(k | 0xFF00_0000, t);
        }
    }
    for pixel in pixels {
        let alpha = *pixel >> 24;
        if alpha == 0 {
            continue;
        }
        let rgb = *pixel | 0xFF00_0000;
        let target = map.get(&rgb).copied().unwrap_or(rgb);
        *pixel = (alpha * (target >> 24) / 255) << 24 | target & 0x00FF_FFFF;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_trim_permutations_and_maps_colours() {
        let atlas = r#"{"sources":[{"type":"minecraft:paletted_permutations","palette_key":"minecraft:trim_base",
            "permutations":{"quartz":"minecraft:trim/quartz"},"textures":["minecraft:trims/items/boots_trim"]}]}"#;
        let sources = PalettedPermutations::from_atlas(atlas);
        let p = sources[0]
            .find("minecraft:trims/items/boots_trim_quartz")
            .unwrap();
        assert_eq!(
            (p.base, p.palette),
            ("minecraft:trims/items/boots_trim", "minecraft:trim/quartz")
        );
        assert!(
            sources[0]
                .find("minecraft:trims/items/boots_trim_gold")
                .is_none()
        );
        let mut pixels = [0xFF11_2233, 0x8011_2233, 0x0011_2233, 0xFF44_5566];
        apply_palette(&mut pixels, &[0xFF11_2233], &[0xFFAA_BBCC]).unwrap();
        assert_eq!(pixels, [0xFFAA_BBCC, 0x80AA_BBCC, 0x0011_2233, 0xFF44_5566]);
    }
    #[test]
    fn malformed_source_is_rejected_not_truncated() {
        // Non-string entries must not be silently dropped/defaulted,
        // leaving a partially applied source behind.
        for atlas in [
            // Non-string texture alongside a valid one.
            r#"{"sources":[{"type":"minecraft:paletted_permutations","palette_key":"minecraft:trim_base",
                "permutations":{"quartz":"minecraft:trim/quartz"},
                "textures":["minecraft:trims/items/boots_trim",42]}]}"#,
            // Non-string permutation target alongside a valid one.
            r#"{"sources":[{"type":"minecraft:paletted_permutations","palette_key":"minecraft:trim_base",
                "permutations":{"quartz":"minecraft:trim/quartz","gold":42},
                "textures":["minecraft:trims/items/boots_trim"]}]}"#,
            // Non-string separator must not fall back to "_".
            r#"{"sources":[{"type":"minecraft:paletted_permutations","palette_key":"minecraft:trim_base",
                "permutations":{"quartz":"minecraft:trim/quartz"},"separator":42,
                "textures":["minecraft:trims/items/boots_trim"]}]}"#,
        ] {
            assert!(PalettedPermutations::from_atlas(atlas).is_empty(), "{atlas}");
        }
    }
    #[test]
    fn unqualified_ids_and_other_sources_still_parse() {
        // Regression for the allocation-free source filter / sprite
        // lookup: an unqualified type id defaults to `minecraft:` (as
        // `qualified` did), other namespaces/sources are ignored, and
        // `find` accepts both qualified and unqualified sprite names.
        let atlas = r#"{"sources":[
            {"type":"minecraft:single","resource":"minecraft:item/stick"},
            {"type":"other:paletted_permutations","palette_key":"trim_base",
             "permutations":{"quartz":"trim/quartz"},"textures":["trims/items/boots_trim"]},
            {"type":"paletted_permutations","palette_key":"trim_base",
             "permutations":{"quartz":"trim/quartz"},"textures":["trims/items/boots_trim"]}]}"#;
        let sources = PalettedPermutations::from_atlas(atlas);
        assert_eq!(sources.len(), 1);
        for sprite in [
            "minecraft:trims/items/boots_trim_quartz",
            "trims/items/boots_trim_quartz",
        ] {
            let p = sources[0].find(sprite).unwrap();
            assert_eq!(
                (p.base, p.palette_key, p.palette),
                (
                    "minecraft:trims/items/boots_trim",
                    "minecraft:trim_base",
                    "minecraft:trim/quartz"
                )
            );
        }
        // Missing / non-array `sources` yields no sources, not a panic.
        assert!(PalettedPermutations::from_atlas("{}").is_empty());
        assert!(PalettedPermutations::from_atlas(r#"{"sources":{}}"#).is_empty());
    }
}
