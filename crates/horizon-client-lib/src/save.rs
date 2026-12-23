//! Save-file helpers gameplay names (adapted from upstream
//! `horizon-client/src/save.rs` and `horizon-client-render/src/chunk.rs`;
//! see PROVENANCE.md). Kept: `LevelShape`, `PendingContainerLoot`, the NBT
//! number/text readers, item encode/decode, durable writes and gzipped
//! `.dat` read/write. Omitted: the Java world save format itself (region
//! files, datafix upgrades on read) — the Bedrock server owns world storage
//! in `src/`; `read_saved_dat` therefore reads a `.dat` as saved, without
//! the upstream datafix upgrade.
use crate::Result;
use horizon_core::nbt::{self, Compound, Limits, NamedTag, Tag};
use std::fs;
use std::io::{Read, Write};
use std::path::Path;

pub use horizon_client_core::nbt_value::{float, number, text};
/// Java-shaped item codec + slot-list pair: public in
/// horizon-items only under test/test-support (its Bedrock
/// production paths use the disk/wire codec), so the re-export
/// is gated the same way; consumers are the demoted
/// boat/minecart/firework/trident save bodies.
#[cfg(any(test, feature = "test-support"))]
pub use horizon_items::item_nbt::{decode_items, encode_items, item_from_nbt, item_to_nbt};

/// A dimension type's build range and skylight (upstream `chunk::LevelShape`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LevelShape {
    pub sky_light: bool,
    /// `DimensionType.hasCeiling`: weather, spawning and maps read it.
    pub has_ceiling: bool,
    pub min_y: i32,
    pub height: i32,
    /// `DimensionType.logicalHeight`: how high portals and chorus fruit reach.
    pub logical_height: i32,
}
impl LevelShape {
    pub const OVERWORLD: Self = Self {
        sky_light: true,
        has_ceiling: false,
        min_y: -64,
        height: 384,
        logical_height: 384,
    };
    pub const NETHER: Self = Self {
        sky_light: false,
        has_ceiling: true,
        min_y: 0,
        height: 256,
        logical_height: 128,
    };
    pub const END: Self = Self {
        sky_light: true,
        has_ceiling: false,
        min_y: 0,
        height: 256,
        logical_height: 256,
    };
}

/// A container's not-yet-rolled loot table, as saved.
#[derive(Clone, Debug, PartialEq)]
pub struct PendingContainerLoot {
    pub table: Tag,
    pub seed: Option<Tag>,
}
impl PendingContainerLoot {
    /// Keep the original tags, including an absent or explicitly zero seed.
    pub fn from_tag(tag: &Tag) -> Option<Self> {
        let table = tag.get("LootTable")?;
        let Tag::String(id) = table else { return None };
        horizon_client_core::identifier::normalize_id(&id.to_string_lossy())?;
        Some(Self {
            table: table.clone(),
            seed: tag.get("LootTableSeed").cloned(),
        })
    }
    pub fn table_id(&self) -> String {
        let Tag::String(id) = &self.table else {
            unreachable!("validated loot table")
        };
        horizon_client_core::identifier::normalize_id(&id.to_string_lossy())
            .expect("validated loot table")
    }
    /// The seed as `getLongOr` reads it: `DoubleTag.longValue` is
    /// `(long) value`, truncating toward zero (so `-0.5` reads as the
    /// omitted seed 0, not -1), and a non-finite double is no seed at
    /// all — both exactly what [`number`] already does for every type.
    pub fn seed_value(&self) -> Option<i64> {
        number(self.seed.as_ref())
    }
    /// Overlay pending metadata without manufacturing an Items list. The table is written as the
    /// identifier it reads as (`RandomizableContainer.trySaveLootTable`,
    /// `ContainerEntity.addChestVehicleSaveData`): an empty string is `minecraft:`.
    /// Both write the seed only when it is not 0.
    pub fn write_tags(&self, map: &mut Compound) {
        map.insert(
            "LootTable".into(),
            Tag::String(self.table_id().as_str().into()),
        );
        map.remove(&"LootTableSeed".into());
        if let Some(seed) = self
            .seed
            .as_ref()
            .filter(|_| matches!(self.seed_value(), Some(v) if v != 0))
        {
            map.insert("LootTableSeed".into(), seed.clone());
        }
        map.remove(&"Items".into());
    }
}

/// `bytes` written to `path` through `<name>_new` and a rename, synced to the disk:
/// never a half-written file in place. Whatever is already at `<name>_new` (a file
/// left by a crash, or a symbolic link) is unlinked, never opened or followed, and
/// the new file is created there exclusively, so a link cannot send the write to
/// another file. When writing or renaming fails, the file created at `<name>_new`
/// is removed again.
pub fn write_durable(path: &Path, bytes: &[u8]) -> Result<()> {
    Ok(write_durable_io(path, bytes)?)
}

/// [`write_durable`], keeping the operating system's error (its kind and code).
pub fn write_durable_io(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir)?;
    let file = path.file_name().and_then(|n| n.to_str()).unwrap_or("data");
    let temporary = path.with_file_name(format!("{file}_new"));
    let mut file = horizon_core::no_follow::create(&temporary)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(error) = written.and_then(|()| fs::rename(&temporary, path)) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    sync_folder(path)
}

/// The folder of `path` synced, so that a rename into it is on the disk (POSIX; Windows has
/// no folder handle to sync, and its rename is journaled by NTFS).
fn sync_folder(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    if let Some(dir) = path.parent() {
        let dir = if dir.as_os_str().is_empty() {
            Path::new(".")
        } else {
            dir
        };
        fs::File::open(dir)?.sync_all()?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// A gzipped `.dat` root tag, read as saved (no datafix upgrade; see module docs).
pub fn read_saved_dat(path: &Path) -> Option<Tag> {
    let bytes = fs::read(path).ok()?;
    let mut raw = Vec::new();
    let decoded = flate2::read::GzDecoder::new(&bytes[..])
        .take(Limits::saved().max_bytes as u64 + 1)
        .read_to_end(&mut raw);
    let raw: &[u8] = if decoded.is_ok() { &raw } else { &bytes };
    nbt::read_named(raw, Limits::saved())
        .ok()
        .map(|(named, _)| named.tag)
}

/// `tag` as a gzipped `.dat` at `path`, written whole.
pub fn write_dat(path: &Path, tag: Tag) -> Result<()> {
    let raw = nbt::write_named(
        &NamedTag {
            name: "".into(),
            tag,
        },
        Limits::saved(),
    )?;
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(&raw)?;
    write_durable(path, &encoder.finish()?)
}

/// Insert or replace a key of a compound tag.
pub fn put(tag: &mut Tag, key: &str, value: Tag) {
    if let Tag::Compound(map) = tag {
        map.insert(key.into(), value);
    }
}
pub fn uuid_tag(u: [i32; 4]) -> Tag {
    Tag::IntArray(u.to_vec())
}
pub fn uuid_from_tag(tag: Option<&Tag>) -> Option<[i32; 4]> {
    match tag? {
        Tag::IntArray(v) if v.len() == 4 => Some([v[0], v[1], v[2], v[3]]),
        Tag::String(s) => uuid_from_text(&s.to_string_lossy()),
        _ => None,
    }
}
/// `UUID.fromString` in its canonical hyphenated form.
pub fn uuid_from_text(s: &str) -> Option<[i32; 4]> {
    let hex: String = s.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 || s.matches('-').count() != 4 {
        return None;
    }
    let v = u128::from_str_radix(&hex, 16).ok()?;
    Some([
        (v >> 96) as i32,
        (v >> 64) as i32,
        (v >> 32) as i32,
        v as i32,
    ])
}
// `DoubleTag.valueOf` / `FloatTag.valueOf` store -0.0 as the shared +0.0
// `ZERO`, so a resting entity's `Motion` reads `0.0d`, never `-0.0d`.
pub fn doubles(values: &[f64]) -> Tag {
    Tag::List(
        values
            .iter()
            .map(|&v| Tag::Double(if v == 0.0 { 0 } else { v.to_bits() }))
            .collect(),
    )
}
pub fn floats(values: &[f32]) -> Tag {
    Tag::List(
        values
            .iter()
            .map(|&v| Tag::Float(if v == 0.0 { 0 } else { v.to_bits() }))
            .collect(),
    )
}
pub fn read_doubles<const N: usize>(tag: Option<&Tag>) -> Option<[f64; N]> {
    match tag? {
        Tag::List(l) if l.len() == N => {
            let mut out = [0.0; N];
            for (o, v) in out.iter_mut().zip(l) {
                *o = float(Some(v))?;
            }
            Some(out)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loot(seed: Option<Tag>) -> PendingContainerLoot {
        PendingContainerLoot {
            table: Tag::String("minecraft:chests/simple_dungeon".into()),
            seed,
        }
    }

    /// A double seed truncates toward zero like `(long) value`, never
    /// floors: `-1.5` is seed -1 and `-0.5` is the omitted seed 0 (so
    /// `write_tags` drops it), and a non-finite double is no seed.
    #[test]
    fn double_seed_truncates_toward_zero() {
        assert_eq!(
            loot(Some(Tag::Double((-1.5_f64).to_bits()))).seed_value(),
            Some(-1)
        );
        assert_eq!(
            loot(Some(Tag::Double((-0.5_f64).to_bits()))).seed_value(),
            Some(0)
        );
        assert_eq!(
            loot(Some(Tag::Double(2.9_f64.to_bits()))).seed_value(),
            Some(2)
        );
        assert_eq!(
            loot(Some(Tag::Double(f64::NAN.to_bits()))).seed_value(),
            None
        );
        assert_eq!(
            loot(Some(Tag::Double(f64::INFINITY.to_bits()))).seed_value(),
            None
        );
        assert_eq!(loot(Some(Tag::Long(-7))).seed_value(), Some(-7));
        assert_eq!(loot(None).seed_value(), None);

        let mut map = Compound::new();
        loot(Some(Tag::Double((-0.5_f64).to_bits()))).write_tags(&mut map);
        assert!(!map.contains_key(&"LootTableSeed".into()));
        let mut map = Compound::new();
        loot(Some(Tag::Double(f64::NAN.to_bits()))).write_tags(&mut map);
        assert!(!map.contains_key(&"LootTableSeed".into()));
    }
}
