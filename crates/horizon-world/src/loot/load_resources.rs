//! Resource-folder loading for the loot engine, copied from Horizon and
//! harmonized at the Bedrock boundary: pack files authored on
//! Windows/Android may carry a UTF-8 BOM (which `serde_json` rejects),
//! a malformed or unreadable file names itself in the load error, a
//! kind folder that exists but cannot be listed errors instead of
//! silently loading as empty (only a missing one is empty), and the cache-key
//! walk follows a symlinked subfolder the way `json_folder` lists it,
//! so a change inside one is not served stale from a held map.
//!
//! Honest limit: this loader's callers (`shared_tables`, `LootData::load`)
//! have no `src/` production caller yet -- the live Bedrock chest and
//! `/loot` path still rolls the transcribed definitions in
//! `src/structures.rs`. Wiring a bundled data root there and deleting
//! that duplicate is integrator work; no synthetic caller is added here.
use super::*;

/// The files of `data/<ns>/<kind>/` of every namespace, by `ns:path`, less
/// those a pack's filter hides (`overlay.hides`).
pub(super) fn load_kind(
    data: &Path,
    kind: &str,
    out: &mut HashMap<String, Value>,
    overlay: &PackOverlay,
) -> io::Result<()> {
    for ns in crate::json_folder::namespaces(data) {
        load_dir(
            &data.join(&ns).join(kind),
            &ns,
            "",
            out,
            kind == "enchantment",
            |name| !overlay.hides(&ns, &format!("{kind}/{name}.json")),
        )?;
    }
    Ok(())
}

/// Every file's path, size and modification time under `dir`, in name order.
/// A symlinked subfolder is followed once per real folder, as
/// `json_folder::list` lists it: the link itself is not the content, and
/// hashing only it would keep serving a held map after the files inside
/// changed; a link cycle ends at the folder already walked.
pub(super) fn hash_files(dir: &Path, hasher: &mut impl std::hash::Hasher) {
    fn walk(
        dir: &Path,
        hasher: &mut impl std::hash::Hasher,
        visited: &mut std::collections::HashSet<std::path::PathBuf>,
    ) {
        use std::hash::Hash;
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let path = entry.path();
            // `fs::metadata` follows the link, where the entry's own
            // metadata describes the link.
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                let real = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
                if visited.insert(real) {
                    walk(&path, hasher, visited);
                }
            } else {
                path.hash(hasher);
                meta.len().hash(hasher);
                meta.modified().ok().hash(hasher);
            }
        }
    }
    let mut visited = std::collections::HashSet::new();
    if let Ok(real) = fs::canonicalize(dir) {
        visited.insert(real);
    }
    walk(dir, hasher, &mut visited);
}

/// A pack file's bytes without a UTF-8 BOM: editors on Windows/Android
/// write one, and `serde_json` refuses the whole document over it.
fn without_bom(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)
}

pub(super) fn load_dir(
    dir: &Path,
    namespace: &str,
    prefix: &str,
    out: &mut HashMap<String, Value>,
    enchantment: bool,
    keep: impl Fn(&str) -> bool,
) -> io::Result<()> {
    // Through `json_folder`: a load holding the folder (the recipes, read by
    // the item tables, the recipe book and the server's sync too) shares one
    // read of it. Only a missing folder is empty (a namespace need not
    // carry every kind); one that exists but cannot be listed -- a file
    // where the folder belongs, a permission the Android/Windows data dir
    // lost -- must not silently load as no tables at all.
    let folder = match crate::json_folder::read(dir) {
        Ok(folder) => folder,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(io::Error::new(
                error.kind(),
                format!("{}: {error}", dir.display()),
            ));
        }
    };
    for file in folder.files.iter().filter(|file| keep(&file.name)) {
        // Name the file: a bare read or serde error leaves a pack author
        // hunting through every table for the unreadable or malformed one.
        let named = |kind: io::ErrorKind, error: &dyn std::fmt::Display| {
            io::Error::new(kind, format!("{}: {error}", file.path.display()))
        };
        let bytes = without_bom(file.bytes().map_err(|error| named(error.kind(), &error))?);
        let value = if enchantment {
            let Some(value) = crate::json_folder::enchantment_definition(bytes, &file.path)
            else {
                continue;
            };
            value
        } else {
            serde_json::from_slice(bytes).map_err(|error| {
                named(
                    error.io_error_kind().unwrap_or(io::ErrorKind::InvalidData),
                    &error,
                )
            })?
        };
        out.insert(format!("{namespace}:{prefix}{}", file.name), value);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::hash::{DefaultHasher, Hasher};

    fn root(tag: &str) -> std::path::PathBuf {
        let root =
            std::env::temp_dir().join(format!("horizon-loot-resources-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        root
    }

    #[test]
    fn a_bom_pack_file_loads_and_a_malformed_one_names_itself() {
        let root = root("bom");
        let dir = root.join("data/minecraft/loot_table/chests");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("bom.json"), b"\xef\xbb\xbf{\"pools\":[]}").unwrap();
        let mut out = HashMap::new();
        load_kind(
            &root.join("data"),
            "loot_table",
            &mut out,
            &PackOverlay::NONE,
        )
        .unwrap();
        assert_eq!(out["minecraft:chests/bom"]["pools"], serde_json::json!([]));

        fs::write(dir.join("broken.json"), b"{").unwrap();
        let error = load_kind(
            &root.join("data"),
            "loot_table",
            &mut HashMap::new(),
            &PackOverlay::NONE,
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("broken.json"),
            "error names the file: {error}"
        );
        fs::remove_dir_all(&root).unwrap();
    }

    /// A missing kind folder is empty, but one that exists and cannot be
    /// listed (here a plain file where the folder belongs) errors naming
    /// itself instead of silently loading as no tables.
    #[test]
    fn an_unlistable_kind_folder_errors_and_a_missing_one_is_empty() {
        let root = root("unlistable");
        let namespace = root.join("data/minecraft");
        fs::create_dir_all(&namespace).unwrap();
        fs::write(namespace.join("loot_table"), b"not a folder").unwrap();

        let mut out = HashMap::new();
        load_kind(
            &root.join("data"),
            "predicate",
            &mut out,
            &PackOverlay::NONE,
        )
        .unwrap();
        assert!(out.is_empty());

        let error = load_kind(
            &root.join("data"),
            "loot_table",
            &mut HashMap::new(),
            &PackOverlay::NONE,
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("loot_table"),
            "error names the folder: {error}"
        );
        fs::remove_dir_all(&root).unwrap();
    }

    /// The cache key sees through a symlinked subfolder (as the listing
    /// does), and a link back to the folder itself ends the walk.
    #[cfg(unix)]
    #[test]
    fn hash_files_follows_a_linked_subfolder_once() {
        let root = root("link");
        let real = root.join("real");
        let dir = root.join("loot_table");
        fs::create_dir_all(&real).unwrap();
        fs::create_dir_all(&dir).unwrap();
        fs::write(real.join("a.json"), b"{}").unwrap();
        std::os::unix::fs::symlink(&real, dir.join("linked")).unwrap();
        std::os::unix::fs::symlink(&dir, dir.join("loop")).unwrap();
        let key = |dir: &Path| {
            let mut hasher = DefaultHasher::new();
            hash_files(dir, &mut hasher);
            hasher.finish()
        };
        let before = key(&dir);
        fs::write(real.join("a.json"), b"{\"pools\":[]}").unwrap();
        assert_ne!(before, key(&dir));
        fs::remove_dir_all(&root).unwrap();
    }
}
