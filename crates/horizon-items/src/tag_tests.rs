use crate::{enchant::Enchantments, items::load_tag_lists};
use horizon_world::{item_defaults, loot::PackOverlay};
use serde_json::{Value, json};
use std::{
    fs,
    ops::Deref,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

/// Unique scratch dir removed on drop, panic included. Names used to be
/// pid-only and several tests never pre-cleaned, so a crashed run left a
/// stale tree that polluted (or, via `create_dir().unwrap()`, failed) the
/// next run reusing that pid. The pid+counter name alone does not fix
/// that: pid reuse restarts the counter, and `create_dir_all` happily
/// reuses the stale tree (contents and all, then `Drop` deletes it).
/// `create_dir` instead fails on a taken name, so collisions are skipped
/// and the returned dir is guaranteed fresh and empty -- and it is one
/// syscall where `create_dir_all` walks the path.
struct TempRoot(PathBuf);

fn temp_root(name: &str) -> TempRoot {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    // Resolve once: the parent fixup below must create the same dir
    // the roots are built under, not whatever TMPDIR says by then.
    let tmp = std::env::temp_dir();
    let mut made_parent = false;
    loop {
        let root = tmp.join(format!(
            "{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        match fs::create_dir(&root) {
            Ok(()) => return TempRoot(root),
            // Taken: a crashed run's leftover (or a pre-planted symlink,
            // which `create_dir_all` would have written through). Skip
            // to the next counter value instead of reusing it.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            // `TMPDIR` itself missing: `create_dir_all` used to create
            // it implicitly, so keep that working, once.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && !made_parent => {
                made_parent = true;
                fs::create_dir_all(&tmp).unwrap();
            }
            Err(e) => panic!("create {}: {e}", root.display()),
        }
    }
}

impl Deref for TempRoot {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn tag_bytes(registry: &str, id: &str, layers: Vec<Vec<u8>>) -> (String, Vec<Vec<u8>>) {
    let (namespace, path) = id.split_once(':').unwrap();
    (format!("tags/{namespace}:{registry}/{path}"), layers)
}

fn tag(registry: &str, id: &str, layers: Vec<Value>) -> (String, Vec<Vec<u8>>) {
    tag_bytes(
        registry,
        id,
        layers
            .into_iter()
            .map(|layer| serde_json::to_vec(&layer).unwrap())
            .collect(),
    )
}

/// The diamond fixture as raw JSON bytes: building 121 `Value` trees just
/// to serialize them again was the fixture's whole cost. The bytes are
/// identical to what `json!` + `to_vec` produced; member ids are still
/// escaped through serde (once each, not once per file), so a member
/// containing a quote stays valid JSON.
fn diamond(registry: &str, members: [&str; 3]) -> Vec<(String, Vec<Vec<u8>>)> {
    let quoted = members.map(|member| serde_json::to_string(member).unwrap());
    let mut files = Vec::with_capacity(3 * 40 + 1);
    // Keys are built directly in their final `tag_bytes` form
    // (`tags/test:{registry}/...`): routing through an intermediate
    // `test:{side}/{depth}` id string cost one extra allocation and a
    // split per file. File order and layer bytes are unchanged; the
    // shared next-join layer is formatted once and cloned/moved into
    // the two sides instead of being formatted twice.
    for depth in 0..40 {
        let next = format!(r##"{{"values":["#test:join/{}"]}}"##, depth + 1).into_bytes();
        let (left, right) = if depth == 0 {
            (
                next,
                format!(
                    r##"{{"values":[{},"#test:join/1",{}]}}"##,
                    quoted[0], quoted[2]
                )
                .into_bytes(),
            )
        } else {
            (next.clone(), next)
        };
        files.push((format!("tags/test:{registry}/left/{depth}"), vec![left]));
        files.push((format!("tags/test:{registry}/right/{depth}"), vec![right]));
        files.push((
            format!("tags/test:{registry}/join/{depth}"),
            vec![
                format!(r##"{{"values":["#test:left/{depth}","#test:right/{depth}"]}}"##)
                    .into_bytes(),
            ],
        ));
    }
    files.push((
        format!("tags/test:{registry}/join/40"),
        vec![
            format!(
                r##"{{"values":[{0},{{"id":{1}}},{0}]}}"##,
                quoted[1], quoted[0]
            )
            .into_bytes(),
        ],
    ));
    files
}

/// The absence assertions need a positive control: without an acyclic
/// sibling that still builds (through its own reference), a resolver
/// rejecting every tag in the registry would pass this test. A
/// self-reference is a one-tag cycle the three-tag ring cannot stand
/// in for: a resolver that only fails multi-tag cycles would keep
/// `test:self` (and its dependent) and still pass the ring assertions.
#[test]
fn item_tag_cycle_rejects_every_member_and_its_dependents() {
    let files = [
        tag(
            "item",
            "c:dough",
            vec![json!({"values": ["minecraft:wheat", "#c:doughs", "#c:foods/dough"]})],
        ),
        tag(
            "item",
            "c:doughs",
            vec![json!({"values": ["minecraft:bread", "#c:foods/dough", "#c:dough"]})],
        ),
        tag(
            "item",
            "c:foods/dough",
            vec![json!({"values": ["#c:dough", "minecraft:cookie", "#c:doughs"]})],
        ),
        tag(
            "item",
            "test:dependent",
            vec![json!({"values": ["#c:doughs", "minecraft:egg"]})],
        ),
        tag(
            "item",
            "test:self",
            vec![json!({"values": ["minecraft:stick", "#test:self"]})],
        ),
        tag(
            "item",
            "test:self_dependent",
            vec![json!({"values": ["#test:self", "minecraft:egg"]})],
        ),
        tag(
            "item",
            "test:acyclic",
            vec![json!({"values": ["#test:acyclic_base", "minecraft:apple"]})],
        ),
        tag(
            "item",
            "test:acyclic_base",
            vec![json!({"values": ["minecraft:cookie"]})],
        ),
    ];
    let tags = load_tag_lists(Path::new(""), "item", &PackOverlay::new(&files)).unwrap();
    for id in [
        "c:dough",
        "c:doughs",
        "c:foods/dough",
        "test:dependent",
        "test:self",
        "test:self_dependent",
    ] {
        assert!(!tags.contains_key(id), "{id}");
    }
    assert_eq!(
        tags["test:acyclic"],
        ["minecraft:cookie", "minecraft:apple"]
    );
}

#[test]
fn acyclic_item_tag_layers_apply_replace_removal_and_readdition_in_order() {
    let files = [
        tag(
            "item",
            "test:recipe",
            vec![
                json!({"values": ["stone"]}),
                json!({"replace": true, "values": ["#test:base", "egg"], "remove": ["#test:removed"]}),
                json!({"values": ["cookie", "bread", "egg"]}),
            ],
        ),
        tag(
            "item",
            "test:base",
            vec![json!({"values": ["cookie", "apple", "wheat"]})],
        ),
        tag("item", "test:removed", vec![json!({"values": ["cookie"]})]),
    ];
    let tags = load_tag_lists(Path::new(""), "item", &PackOverlay::new(&files)).unwrap();
    assert_eq!(
        tags["test:recipe"],
        [
            "minecraft:apple",
            "minecraft:wheat",
            "minecraft:egg",
            "minecraft:cookie",
            "minecraft:bread"
        ]
    );
}

#[test]
fn item_tag_diamond_resolves_past_the_old_depth_limit() {
    let files = diamond(
        "item",
        ["minecraft:stick", "minecraft:apple", "minecraft:bread"],
    );
    let tags = load_tag_lists(Path::new(""), "item", &PackOverlay::new(&files)).unwrap();
    assert_eq!(
        tags["test:join/0"],
        ["minecraft:apple", "minecraft:stick", "minecraft:bread"]
    );
}

#[test]
fn vanilla_convention_item_tags_are_below_content_mod_tags() {
    let root = temp_root("horizon-convention-item-tags");
    let iron = root.join("data/c/tags/item/ingots/iron.json");
    fs::create_dir_all(iron.parent().unwrap()).unwrap();
    fs::write(
        root.join(crate::content_namespaces::MARKER),
        br#"["fixture"]"#,
    )
    .unwrap();
    fs::write(
        root.join("command-registries.json"),
        json!({"by_registry":{"minecraft:item":{"ids":[
            "minecraft:iron_ingot",
            "minecraft:copper_ingot",
            "minecraft:iron_nugget",
            "minecraft:redstone",
            "minecraft:glass",
            "minecraft:gold_ingot"
        ]}}})
        .to_string(),
    )
    .unwrap();
    fs::write(&iron, br#"{"values":["minecraft:gold_ingot"]}"#).unwrap();

    let tags = load_tag_lists(&root, "item", &PackOverlay::NONE).unwrap();

    assert_eq!(
        tags["c:ingots/iron"],
        ["minecraft:iron_ingot", "minecraft:gold_ingot"]
    );
    assert_eq!(tags["c:ingots/copper"], ["minecraft:copper_ingot"]);
    assert_eq!(tags["c:nuggets/iron"], ["minecraft:iron_nugget"]);
    assert_eq!(tags["c:dusts/redstone"], ["minecraft:redstone"]);
    assert_eq!(tags["c:glass_blocks/colorless"], ["minecraft:glass"]);
}

#[test]
fn pack_filter_hides_vanilla_convention_item_tag_seeds() {
    let root = temp_root("horizon-filtered-convention-item-tags");
    let iron = root.join("data/c/tags/item/ingots/iron.json");
    fs::create_dir_all(iron.parent().unwrap()).unwrap();
    fs::write(
        root.join(crate::content_namespaces::MARKER),
        br#"["fixture"]"#,
    )
    .unwrap();
    fs::write(
        root.join("command-registries.json"),
        json!({"by_registry":{"minecraft:item":{"ids":[
            "minecraft:iron_ingot",
            "minecraft:gold_ingot"
        ]}}})
        .to_string(),
    )
    .unwrap();
    fs::write(&iron, br#"{"values":["minecraft:iron_ingot"]}"#).unwrap();

    let filter = horizon_world::pack_filter::PackFilter::from_meta(
        "file/test",
        &json!({"filter":{"block":[{"namespace":"c","path":"^tags/item/"}]}}),
    )
    .unwrap();
    let hidden = [filter];
    let files = [tag(
        "item",
        "c:ingots/iron",
        vec![json!({"values":["minecraft:gold_ingot"]})],
    )];
    let overlay = PackOverlay {
        files: &files,
        hidden: &hidden,
        ..PackOverlay::NONE
    };
    let tags = load_tag_lists(&root, "item", &overlay).unwrap();

    assert_eq!(tags["c:ingots/iron"], ["minecraft:gold_ingot"]);
}

/// #20838 `TagLoader.build`: a world pack's block tag naming a block the
/// registry doesn't have fails to load and is omitted, the game's own
/// stone with it; another tag of the same registry still loads.
#[test]
fn pack_block_tag_missing_a_required_block_is_omitted() {
    let root = temp_root("horizon-tag-required");
    let tags = root.join("data/minecraft/tags/block/mineable");
    fs::create_dir_all(&tags).unwrap();
    fs::write(
        tags.join("pickaxe.json"),
        r#"{"values":["minecraft:stone"]}"#,
    )
    .unwrap();
    fs::write(
        root.join("command-registries.json"),
        json!({"by_registry": {"minecraft:block": {"ids": ["minecraft:stone", "minecraft:oak_log"]}}})
            .to_string(),
    )
    .unwrap();
    let files = [
        tag(
            "block",
            "minecraft:mineable/pickaxe",
            vec![json!({"values": ["minecraft:not_a_block"]})],
        ),
        tag(
            "block",
            "minecraft:logs",
            vec![json!({"values": ["oak_log"]})],
        ),
    ];
    let loaded = load_tag_lists(&root, "block", &PackOverlay::new(&files)).unwrap();
    assert!(!loaded.contains_key("minecraft:mineable/pickaxe"));
    assert_eq!(loaded["minecraft:logs"], ["minecraft:oak_log"]);
}

/// A goat-horn instrument tag naming an instrument no pack defines: an
/// optional element adds nothing, a required one fails its tag (which
/// `TagLoader.build` omits, publishing only built tags), and pack-defined
/// instruments resolve.
#[test]
fn instrument_tag_elements_resolve_against_the_loaded_instruments() {
    let root = temp_root("horizon-tag-instrument");
    for (ns, name) in [("minecraft", "ponder_goat_horn"), ("test", "pack_horn")] {
        let dir = root.join(format!("data/{ns}/instrument"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(format!("{name}.json")), "{}").unwrap();
    }
    let files = [
        tag(
            "instrument",
            "minecraft:regular_goat_horns",
            vec![json!({"replace": true, "values": [
                "test:pack_horn",
                {"id": "test:missing", "required": false},
                "minecraft:ponder_goat_horn",
            ]})],
        ),
        tag(
            "instrument",
            "minecraft:screaming_goat_horns",
            vec![json!({"values": [{"id": "test:missing", "required": true}]})],
        ),
        tag(
            "instrument",
            "minecraft:empty_horns",
            vec![json!({"values": []})],
        ),
    ];
    let loaded = load_tag_lists(&root, "instrument", &PackOverlay::new(&files)).unwrap();
    assert_eq!(
        loaded["minecraft:regular_goat_horns"],
        ["test:pack_horn", "minecraft:ponder_goat_horn"]
    );
    assert!(!loaded.contains_key("minecraft:screaming_goat_horns"));
    assert!(loaded["minecraft:empty_horns"].is_empty());
}

/// #22352: a fluid tag naming a tank-only fluid a mod declared with
/// `declare_fluid` loads (vanilla registers every declared fluid), while
/// one naming a fluid nobody declared still fails as a whole.
#[test]
fn pack_fluid_tag_may_name_a_declared_tank_fluid() {
    let root = temp_root("horizon-tag-declared-fluid");
    fs::write(
        root.join("command-registries.json"),
        json!({"by_registry": {"minecraft:fluid": {"ids": ["minecraft:water"]}}}).to_string(),
    )
    .unwrap();
    let files = [
        tag(
            "fluid",
            "test_mod:gases",
            vec![json!({"values": ["test_code:gas"]})],
        ),
        tag(
            "fluid",
            "test_mod:missing",
            vec![json!({"values": ["test_code:missing"]})],
        ),
    ];
    crate::items::install_declared_fluids(|| vec!["test_code:gas".to_owned()]);
    let loaded = load_tag_lists(&root, "fluid", &PackOverlay::new(&files)).unwrap();
    assert_eq!(loaded["test_mod:gases"], ["test_code:gas"]);
    assert!(!loaded.contains_key("test_mod:missing"));
}

fn load_enchantments(fixture: &str, files: &[(String, Vec<Vec<u8>>)]) -> Enchantments {
    let root = temp_root(&format!("horizon-enchantment-tags-{fixture}"));
    fs::write(root.join("items.json"), "{}").unwrap();
    let defaults = item_defaults::read(&root).unwrap();
    let enchantments = Enchantments::load_with(&root, &PackOverlay::new(files), &defaults);
    enchantments.unwrap()
}

#[test]
fn enchantment_tag_cycle_rejects_its_dependent_tooltip_order() {
    let files = [
        tag(
            "enchantment",
            "test:a",
            vec![json!({"values": ["sharpness", "#test:b", "#test:c"]})],
        ),
        tag(
            "enchantment",
            "test:b",
            vec![json!({"values": ["unbreaking", "#test:c", "#test:a"]})],
        ),
        tag(
            "enchantment",
            "test:c",
            vec![json!({"values": ["mending", "#test:a", "#test:b"]})],
        ),
        tag(
            "enchantment",
            "minecraft:tooltip_order",
            vec![json!({"values": ["protection", "#test:b", "mending"]})],
        ),
    ];
    let enchantments = load_enchantments("cycle", &files);
    for id in ["test:a", "test:b", "test:c", "minecraft:tooltip_order"] {
        assert!(enchantments.tag(id).is_empty(), "{id}");
    }
}

#[test]
fn enchantment_tag_diamond_preserves_first_seen_order_at_depth() {
    let mut files = diamond("enchantment", ["unbreaking", "mending", "sharpness"]);
    files.push(tag(
        "enchantment",
        "minecraft:in_enchanting_table",
        vec![json!({"values": ["efficiency", "#test:join/0", "mending"]})],
    ));
    let enchantments = load_enchantments("diamond", &files);
    let order: Vec<&str> = enchantments
        .tag("minecraft:in_enchanting_table")
        .iter()
        .map(AsRef::as_ref)
        .collect();
    assert_eq!(
        order,
        [
            "minecraft:efficiency",
            "minecraft:mending",
            "minecraft:unbreaking",
            "minecraft:sharpness"
        ]
    );
}
