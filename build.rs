//! Bedrock Horizon build script: Horizon gameplay ON by default,
//! plus honest Helix/data preparation checks (below).
//!
//! Every build of the root `bedrock-horizon` package (lib, bin,
//! tests, and the Android cdylib the APK script builds from the
//! lib) gets `--cfg bedrock_horizon_gameplay`, so the direct
//! `horizon_gameplay::*` paths in `src/entities.rs` /
//! `src/villager.rs` compile in without anyone remembering a
//! `RUSTFLAGS` incantation. The build scripts under `scripts/`
//! inherit this automatically because they all invoke cargo on
//! this package; none of them sets or clears the cfg itself.
//!
//! Opt-out (bisect / fallback comparison only):
//!
//! ```text
//! BH_NO_HORIZON_GAMEPLAY=1 cargo build
//! BH_NO_HORIZON_GAMEPLAY=1 scripts/build-candidate.sh apk
//! ```
//!
//! With the opt-out set, the cfg is not emitted and the Bedrock
//! fallback adapters run instead. `1` is the documented value;
//! `true` / `yes` / `on` (any case) are accepted as synonyms.
//! Any other value (including `0` and unset) keeps gameplay ON.
//!
//! Honest scope: turning the cfg on only compiles the gated code
//! in. A gated system is live only where a real caller reaches
//! it. Today that is the 200-tick villager social pass in
//! `tick_mobs_impl` and ground loot: `server.rs` calls
//! `tick_mobs_with_items` / `tick_mobs_single_with_items` with
//! `&mut dim.items`, so `mob_loot_pickup` ->
//! `horizon_mob_loot_tick` (mob looting + villager pickups) runs
//! on the live server. Compiled-in code with no live caller
//! (e.g. the `DirectHorizonGameplay` adapter struct; the social
//! pass instantiates `DirectVillagerGameplay` instead) does not
//! run just because this cfg is set. See
//! `tests/horizon_gameplay_items_wiring.rs` for the pinned scope.
//!
//! Helix/data preparation: this script prepares nothing and
//! fabricates no data. It only fails early, with the exact
//! missing paths, when a compile-time embedded data file is
//! absent/empty (instead of a cryptic `include_str!` error deep
//! in `src/helix_sidecar.rs` / `src/registry.rs`), and warns
//! when the default `worldgenerator=bedrock` (Helix Go) sidecar
//! binary or its registry data is not installed, because such a
//! build otherwise succeeds silently and only at runtime logs
//! the missing sidecar and falls back to the `java` generator.
//! The warning is not a build failure: the `java` fallback is a
//! real supported path and Android sidecar packaging is a
//! separate, not-yet-done step (see
//! `tools/helix-sidecar/README.md`).

use std::env;
use std::path::{Path, PathBuf};

/// Data files embedded at compile time via `include_str!`.
/// Missing/empty ones make compilation impossible, so name
/// them all at once instead of failing on the first include.
const COMPILE_DATA: &[&str] = &[
    "data/block_registry.txt",
    "data/item_table.txt",
    "tools/helix-sidecar/substitutes/\
     blocks-1.26.70-to-1.21.50.tsv",
    "tools/helix-sidecar/substitutes/\
     biomes-1.26.70-to-1.21.50.tsv",
];

/// Registry files the Helix sidecar reads at runtime from its
/// data dir (`overworld/testdata` in a Helix checkout).
const HELIX_DATA_FILES: &[&str] = &[
    "block_palette.nbt",
    "block_types.json",
    "block_light.json",
    "block_translucency.json",
    "biomes.json",
];

fn check_compile_data(root: &Path) {
    let mut missing = Vec::new();
    for rel in COMPILE_DATA {
        // Re-check when a data file appears/changes; without
        // any rerun-if-changed, cargo would not re-run this
        // script after the file is restored.
        println!("cargo:rerun-if-changed={rel}");
        let ok = std::fs::metadata(root.join(rel))
            .map(|m| m.is_file() && m.len() > 0)
            .unwrap_or(false);
        if !ok {
            missing.push(*rel);
        }
    }
    if !missing.is_empty() {
        panic!(
            "velors build data not prepared: missing or empty \
             compile-time data file(s): {}. Restore them from \
             the repository (substitute tables: regenerate per \
             tools/helix-sidecar/README.md); build.rs does not \
             fabricate registry data.",
            missing.join(", ")
        );
    }
}

fn helix_data_ready(root: &Path) -> bool {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Ok(dir) = env::var("HELIX_DATA_DIR") {
        dirs.push(PathBuf::from(dir));
    }
    if let Ok(dir) = env::var("HELIX_WORLDGEN_DIR") {
        dirs.push(PathBuf::from(dir).join("overworld/testdata"));
    }
    dirs.push(
        root.join("tools/helix-sidecar/.helix/worldgen")
            .join("overworld/testdata"),
    );
    dirs.iter().any(|dir| {
        HELIX_DATA_FILES
            .iter()
            .all(|name| dir.join(name).is_file())
    })
}

fn warn_if_helix_unprepared(root: &Path) {
    for var in [
        "HELIX_SIDECAR_BIN",
        "HELIX_DATA_DIR",
        "HELIX_WORLDGEN_DIR",
    ] {
        println!("cargo:rerun-if-env-changed={var}");
    }
    // Installing the sidecar creates files in this directory,
    // which re-runs this script and clears the warning.
    println!("cargo:rerun-if-changed=tools/helix-sidecar");

    let binary_ready = match env::var("HELIX_SIDECAR_BIN") {
        // Set-but-missing is authoritative at runtime (loud
        // error, no fallthrough), so mirror that here.
        Ok(bin) => Path::new(&bin).is_file(),
        Err(_) => [
            "tools/helix-sidecar/helix-sidecar",
            "tools/helix-sidecar/helix-sidecar.exe",
            "helix-sidecar",
            "helix-sidecar.exe",
        ]
        .iter()
        .any(|rel| root.join(rel).is_file()),
    };
    let data_ready = helix_data_ready(root);
    if !binary_ready || !data_ready {
        let mut missing = Vec::new();
        if !binary_ready {
            missing.push("sidecar binary");
        }
        if !data_ready {
            missing.push("Helix registry data");
        }
        println!(
            "cargo:warning=Helix not prepared ({} missing): \
             default worldgenerator=bedrock will log the \
             missing sidecar at runtime and fall back to the \
             java generator. Run tools/helix-sidecar/install.sh \
             (git, Go, network) or set HELIX_SIDECAR_BIN and \
             HELIX_DATA_DIR/HELIX_WORLDGEN_DIR.",
            missing.join(" + ")
        );
    }
}

fn main() {
    // Declare the custom cfg so rustc's unexpected_cfgs lint
    // knows it is intentional, in BOTH modes (opt-out builds
    // still contain `#[cfg(bedrock_horizon_gameplay)]` sites).
    println!("cargo:rustc-check-cfg=cfg(bedrock_horizon_gameplay)");
    // Re-run when the opt-out knob changes; without this, cargo
    // would reuse the previous cfg decision from cache.
    println!("cargo:rerun-if-env-changed=BH_NO_HORIZON_GAMEPLAY");

    let root = env::var("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    check_compile_data(&root);
    warn_if_helix_unprepared(&root);

    let opted_out = env::var("BH_NO_HORIZON_GAMEPLAY")
        .map(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on"
            )
        })
        .unwrap_or(false);

    if opted_out {
        println!(
            "cargo:warning=BH_NO_HORIZON_GAMEPLAY set: building \
             WITHOUT --cfg bedrock_horizon_gameplay (Bedrock \
             fallback adapters; not the default build)"
        );
        // Marker so tests can tell an intentional opt-out build
        // apart from the default (see the wiring tests).
        println!("cargo:rustc-env=BH_HORIZON_GAMEPLAY_CFG=off");
    } else {
        println!("cargo:rustc-cfg=bedrock_horizon_gameplay");
        println!("cargo:rustc-env=BH_HORIZON_GAMEPLAY_CFG=on");
    }
}
