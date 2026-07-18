//! Loading packs from disk and the resource-pack serving model.
//!
//! Discovery follows BDS: each pack is a folder (or unzipped `.mcpack`/`.zip`)
//! containing a `manifest.json`; the loader reads the manifest to classify the
//! pack and, for behavior packs, enumerates the data files (`items/`, `blocks/`,
//! `recipes/`). Resource packs are served to the client in fixed-size chunks
//! ([`ResourcePackServing`]), the pack-download sequence BDS uses.

use std::path::{Path, PathBuf};

use crate::error::AddonError;
use crate::manifest::{Manifest, PackKind};

/// A loaded pack: its manifest and root directory.
#[derive(Debug, Clone)]
pub struct Pack {
    /// The parsed manifest.
    pub manifest: Manifest,
    /// The pack's root directory.
    pub root: PathBuf,
}

impl Pack {
    /// Loads a pack from a directory containing `manifest.json`.
    pub fn load(dir: &Path) -> Result<Self, AddonError> {
        let manifest_path = dir.join("manifest.json");
        if !manifest_path.exists() {
            return Err(AddonError::NoManifest(dir.display().to_string()));
        }
        let text = std::fs::read_to_string(&manifest_path)?;
        let manifest = Manifest::parse(&text)?;
        Ok(Self {
            manifest,
            root: dir.to_path_buf(),
        })
    }

    /// The pack kind.
    pub fn kind(&self) -> PackKind {
        self.manifest.kind()
    }

    /// The JSON files under a behavior-pack subdirectory (`items`, `blocks`,
    /// `recipes`), sorted for deterministic load order. Empty if absent.
    pub fn data_files(&self, subdir: &str) -> Vec<PathBuf> {
        let dir = self.root.join(subdir);
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .collect();
        files.sort();
        files
    }
}

/// Loads every pack under a packs directory (each pack in its own subfolder).
///
/// Subfolders without a `manifest.json` are skipped (not an error — the
/// directory may hold unrelated files), matching BDS's lenient discovery.
pub fn load_all(packs_dir: &Path) -> Result<Vec<Pack>, AddonError> {
    let mut packs = Vec::new();
    if !packs_dir.exists() {
        return Ok(packs);
    }
    let mut entries: Vec<PathBuf> = std::fs::read_dir(packs_dir)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    entries.sort();
    for dir in entries {
        match Pack::load(&dir) {
            Ok(pack) => packs.push(pack),
            Err(AddonError::NoManifest(_)) => {} // skip non-pack folders
            Err(e) => return Err(e),
        }
    }
    Ok(packs)
}

/// The resource-pack download served to a client in fixed-size chunks.
#[derive(Debug, Clone)]
pub struct ResourcePackServing {
    /// Pack UUID.
    pub uuid: String,
    /// Total pack size in bytes.
    pub total_size: u64,
    /// Chunk size in bytes (from `[resource-packs] max-chunk-size-kb`).
    pub chunk_size: u64,
}

impl ResourcePackServing {
    /// A serving plan for a pack of `total_size` bytes at `chunk_size_kb` KiB
    /// chunks (clamped to a sane minimum).
    pub fn new(uuid: String, total_size: u64, chunk_size_kb: u64) -> Self {
        Self {
            uuid,
            total_size,
            chunk_size: chunk_size_kb.max(1) * 1024,
        }
    }

    /// The number of chunks the pack is split into (the client requests each
    /// by index in the pack-download sequence).
    pub fn chunk_count(&self) -> u32 {
        if self.total_size == 0 {
            return 0;
        }
        u32::try_from(self.total_size.div_ceil(self.chunk_size)).unwrap_or(u32::MAX)
    }

    /// The byte range `[start, end)` of chunk `index`, or `None` if out of range.
    pub fn chunk_range(&self, index: u32) -> Option<(u64, u64)> {
        let start = u64::from(index) * self.chunk_size;
        if start >= self.total_size {
            return None;
        }
        let end = (start + self.chunk_size).min(self.total_size);
        Some((start, end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_pack(dir: &Path, manifest: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("manifest.json"), manifest).unwrap();
    }

    const BP: &str = r#"{"format_version":2,"header":{"name":"BP","uuid":"u","version":[0,0,1]},"modules":[{"type":"data"}]}"#;

    #[test]
    fn loads_a_pack_and_its_data_files() {
        let tmp = tempfile::tempdir().unwrap();
        let pack_dir = tmp.path().join("MyBP");
        write_pack(&pack_dir, BP);
        std::fs::create_dir_all(pack_dir.join("items")).unwrap();
        std::fs::write(pack_dir.join("items/ruby.json"), "{}").unwrap();
        std::fs::write(pack_dir.join("items/notes.txt"), "x").unwrap();

        let pack = Pack::load(&pack_dir).unwrap();
        assert_eq!(pack.kind(), PackKind::Behavior);
        let items = pack.data_files("items");
        assert_eq!(items.len(), 1, "only .json files");
        assert!(items[0].ends_with("ruby.json"));
        assert!(pack.data_files("blocks").is_empty(), "absent subdir");
    }

    #[test]
    fn load_all_skips_non_pack_folders() {
        let tmp = tempfile::tempdir().unwrap();
        write_pack(&tmp.path().join("pack_a"), BP);
        std::fs::create_dir_all(tmp.path().join("not_a_pack")).unwrap();
        let packs = load_all(tmp.path()).unwrap();
        assert_eq!(packs.len(), 1);
    }

    #[test]
    fn missing_directory_is_empty_not_an_error() {
        let packs = load_all(Path::new("/nonexistent/velors/packs")).unwrap();
        assert!(packs.is_empty());
    }

    #[test]
    fn resource_serving_chunks_the_pack() {
        // 250 KiB pack at 100 KiB chunks -> 3 chunks.
        let serving = ResourcePackServing::new("u".into(), 250 * 1024, 100);
        assert_eq!(serving.chunk_count(), 3);
        assert_eq!(serving.chunk_range(0), Some((0, 100 * 1024)));
        assert_eq!(serving.chunk_range(2), Some((200 * 1024, 250 * 1024)));
        assert_eq!(serving.chunk_range(3), None, "past the end");
    }

    #[test]
    fn empty_pack_has_no_chunks() {
        let serving = ResourcePackServing::new("u".into(), 0, 100);
        assert_eq!(serving.chunk_count(), 0);
        assert_eq!(serving.chunk_range(0), None);
    }
}
