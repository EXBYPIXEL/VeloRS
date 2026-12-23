use super::*;
use serde_json::{Value, json};

/// Fixture tree removed on drop, including when an assertion panics, so a
/// failed run cannot leak a stale directory into the shared temp dir.
struct TempRoot(std::path::PathBuf);

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn lenient_lang_files_load_enchantment_names_with_vanilla_precedence() {
    // Unique per invocation and created with `create_dir`, never deleted
    // first: a pid-only path is reused on in-process reruns, and blindly
    // removing/writing through a pre-existing (possibly symlinked) tree at
    // that predictable path would destroy or follow whatever sits there.
    static NEXT_ROOT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let root_guard = loop {
        let seq = NEXT_ROOT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let candidate = std::env::temp_dir().join(format!(
            "horizon_enchant_lenient_lang_{}_{seq}",
            std::process::id()
        ));
        match std::fs::create_dir(&candidate) {
            Ok(()) => break TempRoot(candidate),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => panic!("create {}: {e}", candidate.display()),
        }
    };
    let root = &root_guard.0;
    let write_raw = |rel: &str, body: &str| {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, body).unwrap();
    };
    let definition = |description: Value| {
        serde_json::to_string(&json!({
            "description": description,
            "supported_items": "#minecraft:enchantable/sword",
            "weight": 5,
            "max_level": 1,
            "min_cost": {"base": 1, "per_level_above_first": 10},
            "max_cost": {"base": 50, "per_level_above_first": 10},
            "anvil_cost": 1,
            "slots": ["mainhand"],
        }))
        .unwrap()
    };
    write_raw(
        "data/minecraft/enchantment/mending.json",
        &definition(json!({"translate": "enchantment.minecraft.mending"})),
    );
    write_raw(
        "data/harvestmod/enchantment/scythe.json",
        &definition(json!({"translate": "enchantment.harvestmod.scythe"})),
    );
    write_raw(
        "data/harvestmod/enchantment/rank.json",
        &definition(json!({"translate": "enchantment.harvestmod.rank"})),
    );
    // Lenient vanilla en_us.json: `#` comment and `%d` format specifier.
    write_raw(
        "assets/minecraft/lang/en_us.json",
        "# vanilla comment\n{\"enchantment.minecraft.mending\": \"Mending %d\"}\n",
    );
    // Lenient mod en_us.json: `//` comment, unquoted value, `%d` format, and a clash on vanilla's key.
    write_raw(
        "assets/harvestmod/lang/en_us.json",
        "// mod comment\n{\n  \"enchantment.minecraft.mending\": \"Mod Mending\",\n  \"enchantment.harvestmod.scythe\": \"Scythe %d\",\n  \"enchantment.harvestmod.rank\": 42\n}\n",
    );
    write_raw("items.json", "{}");
    let defaults = horizon_world::item_defaults::read(root).unwrap();
    let loaded = Enchantments::load(root, &defaults).unwrap();
    // Vanilla wins a clash and rewrites `%d` to `%s`.
    assert_eq!(
        loaded.get("minecraft:mending").unwrap().description,
        "Mending %s"
    );
    // Mod's lenient entries load with `%d` rewritten and numeric value converted.
    assert_eq!(
        loaded.get("harvestmod:scythe").unwrap().description,
        "Scythe %s"
    );
    assert_eq!(loaded.get("harvestmod:rank").unwrap().description, "42");
    // Cleanup is the guard's job (also on panic); a cleanup failure must
    // not turn passing assertions into a failing test.
}
