//! End-to-end tests of the layered loading pipeline: precedence, provenance,
//! presets, unknown keys, validation, and the generated default file.

use std::path::PathBuf;

use velors_config::{ConfigError, LoadOptions, Preset, ValueSource, load, print_with_sources};

struct Sandbox {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Sandbox {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        Self { _dir: dir, root }
    }

    fn write(&self, rel: &str, contents: &str) {
        let path = self.root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }

    fn options(&self) -> LoadOptions {
        LoadOptions {
            config_path: self.root.join("velors.toml"),
            write_default_if_missing: false,
            env: Some(Vec::new()), // isolate from the real process environment
            cli_sets: Vec::new(),
        }
    }
}

#[test]
fn missing_file_yields_pure_defaults() {
    let sandbox = Sandbox::new();
    let loaded = load(&sandbox.options()).unwrap();
    assert_eq!(loaded.config, velors_config::VelorsConfig::default());
    assert!(loaded.provenance.is_empty());
    assert!(!loaded.generated_default_file);
}

#[test]
fn missing_file_is_generated_when_asked() {
    let sandbox = Sandbox::new();
    let mut opts = sandbox.options();
    opts.write_default_if_missing = true;
    let loaded = load(&opts).unwrap();
    assert!(loaded.generated_default_file);
    assert!(sandbox.root.join("velors.toml").exists());

    // A second load reads the file we just wrote and reproduces the defaults.
    let reloaded = load(&sandbox.options()).unwrap();
    assert_eq!(reloaded.config, velors_config::VelorsConfig::default());
}

#[test]
fn precedence_is_file_dropins_env_cli() {
    let sandbox = Sandbox::new();
    sandbox.write(
        "velors.toml",
        "[server]\nmotd = \"from file\"\nport = 20001\nmax-players = 7\n",
    );
    sandbox.write(
        "conf.d/10-a.toml",
        "[server]\nmotd = \"from drop-in a\"\nport = 20002\n",
    );
    sandbox.write("conf.d/20-b.toml", "[server]\nmotd = \"from drop-in b\"\n");

    let mut opts = sandbox.options();
    opts.env = Some(vec![("VELORS__SERVER__PORT".into(), "20003".into())]);
    opts.cli_sets = vec!["server.view-distance=8".into()];

    let loaded = load(&opts).unwrap();
    let server = &loaded.config.server;
    assert_eq!(server.motd, "from drop-in b", "later drop-in wins");
    assert_eq!(server.port, 20003, "env beats drop-ins");
    assert_eq!(
        server.max_players, 7,
        "file value survives when nothing overrides it"
    );
    assert_eq!(server.view_distance, 8, "cli wins");

    assert!(
        matches!(loaded.provenance["server.motd"], ValueSource::DropIn(ref p)
        if p.ends_with("20-b.toml"))
    );
    assert!(
        matches!(loaded.provenance["server.port"], ValueSource::Env(ref v)
        if v == "VELORS__SERVER__PORT")
    );
    assert!(matches!(
        loaded.provenance["server.max-players"],
        ValueSource::File(_)
    ));
    assert!(matches!(
        loaded.provenance["server.view-distance"],
        ValueSource::Cli
    ));
    assert!(
        !loaded.provenance.contains_key("server.tick-rate"),
        "defaults have no entry"
    );
}

#[test]
fn preset_applies_below_user_keys() {
    let sandbox = Sandbox::new();
    sandbox.write(
        "velors.toml",
        "preset = \"lobby\"\n\n[entities]\nmob-spawning = true\n",
    );
    let loaded = load(&sandbox.options()).unwrap();

    assert_eq!(loaded.config.preset, Preset::Lobby);
    assert!(
        !loaded.config.world.generation.enabled,
        "lobby preset disables generation"
    );
    assert!(
        !loaded.config.lighting.enabled,
        "lobby preset disables lighting"
    );
    assert!(
        loaded.config.entities.mob_spawning,
        "user key overrides the preset"
    );
    assert!(matches!(
        loaded.provenance["world.generation.enabled"],
        ValueSource::Preset(Preset::Lobby)
    ));
    assert!(matches!(
        loaded.provenance["entities.mob-spawning"],
        ValueSource::File(_)
    ));
}

#[test]
fn preset_can_come_from_cli() {
    let sandbox = Sandbox::new();
    let mut opts = sandbox.options();
    opts.cli_sets = vec!["preset=pvp".into()];
    let loaded = load(&opts).unwrap();
    assert_eq!(loaded.config.preset, Preset::Pvp);
    assert!(!loaded.config.entities.mob_ai);
}

#[test]
fn unknown_keys_name_the_layer_and_suggest() {
    let sandbox = Sandbox::new();
    sandbox.write("velors.toml", "[server]\nmax-player = 5\n");
    let err = load(&sandbox.options()).unwrap_err();
    let ConfigError::UnknownKeys(keys) = err else {
        panic!("expected UnknownKeys, got {err}")
    };
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].key, "server.max-player");
    assert!(keys[0].origin.ends_with("velors.toml"));
    assert_eq!(keys[0].suggestion.as_deref(), Some("server.max-players"));
}

#[test]
fn out_of_range_values_report_key_and_bounds() {
    let sandbox = Sandbox::new();
    sandbox.write("velors.toml", "[chunks]\nsend-per-tick = 0\n");
    let err = load(&sandbox.options()).unwrap_err();
    let ConfigError::Invalid(errors) = err else {
        panic!("expected Invalid, got {err}")
    };
    let message = errors[0].to_string();
    assert_eq!(message, "`chunks.send-per-tick` must be 1\u{2013}64, got 0");
}

#[test]
fn all_validation_errors_are_collected_not_just_the_first() {
    let sandbox = Sandbox::new();
    sandbox.write(
        "velors.toml",
        "[chunks]\nsend-per-tick = 0\n\n[network.rcon]\nenabled = true\n",
    );
    let err = load(&sandbox.options()).unwrap_err();
    let ConfigError::Invalid(errors) = err else {
        panic!("expected Invalid, got {err}")
    };
    assert_eq!(errors.len(), 2, "both violations reported: {errors:?}");
}

#[test]
fn type_errors_name_the_key() {
    let sandbox = Sandbox::new();
    sandbox.write("velors.toml", "[server]\nport = \"nineteen\"\n");
    let err = load(&sandbox.options()).unwrap_err();
    let ConfigError::Deserialize { key, .. } = err else {
        panic!("expected Deserialize, got {err}")
    };
    assert_eq!(key, "server.port");
}

#[test]
fn shape_mismatch_is_a_clear_error() {
    let sandbox = Sandbox::new();
    sandbox.write("velors.toml", "world = 5\n");
    let err = load(&sandbox.options()).unwrap_err();
    assert!(
        matches!(err, ConfigError::Shape { ref key, expected: "a table", .. } if key == "world")
    );
}

#[test]
fn print_config_shows_value_sources() {
    let sandbox = Sandbox::new();
    sandbox.write("velors.toml", "[server]\nmotd = \"Printed\"\n");
    let mut opts = sandbox.options();
    opts.env = Some(vec![("VELORS__SERVER__PORT".into(), "20009".into())]);
    let loaded = load(&opts).unwrap();

    let dump = print_with_sources(&loaded);
    let motd_line = dump.lines().find(|l| l.starts_with("motd = ")).unwrap();
    assert!(motd_line.contains("velors.toml"), "line was: {motd_line}");
    let port_line = dump.lines().find(|l| l.starts_with("port = ")).unwrap();
    assert!(
        port_line.contains("env VELORS__SERVER__PORT"),
        "line was: {port_line}"
    );
    let tick_line = dump
        .lines()
        .find(|l| l.starts_with("tick-rate = "))
        .unwrap();
    assert!(
        tick_line.contains("built-in default"),
        "line was: {tick_line}"
    );
}

#[test]
fn bad_preset_name_is_rejected_with_the_choices() {
    let sandbox = Sandbox::new();
    sandbox.write("velors.toml", "preset = \"survival\"\n");
    let err = load(&sandbox.options()).unwrap_err().to_string();
    assert!(err.contains("unknown preset"), "was: {err}");
    assert!(
        err.contains("vanilla | lobby | pvp | creative | custom"),
        "was: {err}"
    );
}

#[test]
fn toggles_gate_in_both_states() {
    // Every toggle tested in both states at the config level: flipping a boolean
    // must round-trip and be visible; subsystems add behavioral tests per phase.
    type Getter = fn(&velors_config::VelorsConfig) -> bool;
    let sandbox = Sandbox::new();
    let toggles: [(&str, Getter); 4] = [
        ("lighting.enabled", |c| c.lighting.enabled),
        ("entities.mob-ai", |c| c.entities.mob_ai),
        ("world.generation.enabled", |c| c.world.generation.enabled),
        ("network.encryption", |c| c.network.encryption),
    ];
    for (key, field) in toggles {
        for value in [true, false] {
            let mut opts = sandbox.options();
            opts.cli_sets = vec![format!("{key}={value}")];
            let loaded = load(&opts).unwrap();
            assert_eq!(
                field(&loaded.config),
                value,
                "{key} did not gate to {value}"
            );
        }
    }
}
