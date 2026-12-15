//! velors server configuration: `server.properties` + data-directory
//! layout (plugins/, datapacks/, worlds/, ...).
//!
//! Loading order (later wins): built-in defaults, then
//! `<data-dir>/server.properties` (created with comments on first run),
//! then `VELORS_*` env vars (legacy `POCKETRUST_*` fallback), then CLI
//! `velors [port] [--data-dir <path>]`.
//!
//! Data directory precedence: `--data-dir` CLI, then
//! `VELORS_DATA_DIR`, then the Android app-private storage hint
//! (Java passes `getFilesDir()` via JNI, see lib.rs), then an
//! existing install in the working directory (back-compat), then
//! the per-OS data directory for a fresh desktop install
//! (Windows `%APPDATA%\velors`, macOS
//! `~/Library/Application Support/velors`, Linux
//! `$XDG_DATA_HOME/velors` or `~/.local/share/velors`); see
//! [`persistence::resolve_data_dir`]. `/reload` re-reads
//! server.properties live; properties that need a restart (port,
//! threads, seed...) are reported by name instead of silently ignored.
//!
//! This file is generated from one property table so the documented
//! spec, the rendered default file and the parser cannot drift apart;
//! edit the table in the generator, not the match arms by hand.

use std::path::{Path, PathBuf};

/// Crash-safe persistence (atomic writes, backups, player/entity/
/// snapshot formats, per-OS data dirs). Mounted here until lib.rs
/// grows `pub mod persistence;`; then remove this mount so there is
/// exactly one copy of the types.
#[path = "persistence.rs"]
pub mod persistence;

/// User-visible software name (binary, app label, MOTD, banner).
pub const SOFTWARE_NAME: &str = "velors";
/// velors release version (Cargo package version).
pub const SOFTWARE_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const PROTOCOL_VERSION: u32 = 766;
pub const MINECRAFT_VERSION: &str = "1.21.50";
pub const RAKNET_PROTOCOL: u8 = 11;
pub const MAGIC: [u8; 16] = [
    0x00, 0xff, 0xff, 0x00, 0xfe, 0xfe, 0xfe, 0xfe,
    0xfd, 0xfd, 0xfd, 0xfd, 0x12, 0x34, 0x56, 0x78,
];
pub const SEA_LEVEL: i32 = 63;
pub const WORLD_SEED: i64 = 20261214;

/// World-generation module toggles passed into worldgen/structures.
/// All default on (full vanilla-style generation); turning one off
/// removes exactly that stage from newly generated chunks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GenOptions {
    pub generation: bool,
    pub structures: bool,
    pub caves: bool,
    pub ores: bool,
    pub trees: bool,
    pub decoration: bool,
    pub flat: bool,
    pub void: bool,
}
impl Default for GenOptions {
    fn default() -> Self {
        GenOptions { generation: true, structures: true, caves: true,
            ores: true, trees: true, decoration: true,
            flat: false, void: false }
    }
}
impl GenOptions {
    pub fn is_flat_or_void(&self) -> bool {
        !self.generation || self.flat || self.void
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    // -- Server identity & access
    pub server_name: String,
    pub motd: String,
    pub max_players: u32,
    pub online_mode: bool,
    pub white_list: bool,
    pub op_all_players: bool,
    pub allow_cheats: bool,
    // -- World
    pub level_name: String,
    pub world_seed: i64,
    /// True when level-seed was set manually (properties/env).
    /// Empty level-seed parses to a random i64 seed (vanilla);
    /// resolve_world_seed persists it in
    /// worlds/<level-name>/seed.txt for a new world and reuses
    /// the persisted seed on later starts.
    pub seed_specified: bool,
    /// How world_seed was resolved: manual|persisted|random|default.
    pub seed_source: String,
    pub world_type: String,
    pub gamemode: i32,
    pub force_gamemode: bool,
    pub difficulty: i32,
    pub hardcore: bool,
    pub view_distance: i32,
    pub simulation_distance: i32,
    pub tick_rate: f64,
    pub spawn_protection: i32,
    pub max_world_size: i32,
    pub player_idle_timeout: i64,
    // -- Modules (modular toggles)
    pub generation_enabled: bool,
    pub structures_enabled: bool,
    pub caves_enabled: bool,
    pub ores_enabled: bool,
    pub trees_enabled: bool,
    pub decoration_enabled: bool,
    pub mob_ai_enabled: bool,
    pub mob_spawning_enabled: bool,
    pub lighting_enabled: bool,
    pub weather_enabled: bool,
    pub autosave_enabled: bool,
    pub entities_enabled: bool,
    pub nether_enabled: bool,
    pub end_enabled: bool,
    pub plugins_enabled: bool,
    pub datapacks_enabled: bool,
    pub resource_packs_enabled: bool,
    pub behavior_packs_enabled: bool,
    // -- Gameplay
    pub pvp: bool,
    pub hunger_enabled: bool,
    pub fall_damage: bool,
    pub fire_damage: bool,
    pub drowning_damage: bool,
    pub freeze_damage: bool,
    pub natural_regeneration: bool,
    pub keep_inventory: bool,
    pub mob_griefing: bool,
    pub do_mob_loot: bool,
    pub do_tile_drops: bool,
    pub do_entity_drops: bool,
    pub tnt_explodes: bool,
    pub respawn_blocks_explode: bool,
    pub show_coordinates: bool,
    pub show_death_messages: bool,
    pub command_block_output: bool,
    pub send_command_feedback: bool,
    pub do_insomnia: bool,
    pub do_daylight_cycle: bool,
    pub do_weather_cycle: bool,
    pub do_fire_tick: bool,
    pub immediate_respawn: bool,
    pub spawn_animals: bool,
    pub spawn_monsters: bool,
    pub spawn_npcs: bool,
    pub natural_spawn_interval_ticks: u64,
    pub mob_cap_multiplier: f64,
    pub random_tick_speed: i64,
    pub spawn_radius: i64,
    pub max_command_chain_length: i64,
    pub weather_cycle_interval_ticks: u64,
    pub allow_flight: bool,
    pub chat_enabled: bool,
    pub command_blocks_enabled: bool,
    pub entity_visibility_distance: f64,
    pub item_despawn_seconds: u64,
    // -- Storage & logging (Pumpkin-style console, docs/CONSOLE_SPEC.md)
    pub log_level: String,
    pub log_color: bool,
    pub log_timestamp: bool,
    pub log_timestamp_format: String,
    pub log_threads: bool,
    pub log_thread_ids: bool,
    pub log_target: bool,
    pub console_tty: bool,
    pub console_enabled: bool,
    // -- Network
    pub max_packet_size: usize,
    // -- World
    pub initial_time_of_day: i64,
    // -- Network
    pub port: u16,
    pub server_ip: String,
    pub max_mtu: u16,
    pub compression_enabled: bool,
    pub compression_threshold: u16,
    pub session_timeout_seconds: u64,
    pub chunk_send_budget: usize,
    pub join_chunk_budget: usize,
    // -- Threads & performance
    pub threads: usize,
    pub network_threads: usize,
    pub chunk_generation_threads: usize,
    pub entity_threads: usize,
    pub max_cached_chunks: usize,
    // -- Storage & logging
    pub autosave_interval_seconds: u64,
    pub log_to_file: bool,
    pub player_data_saving: bool,
    pub crash_reports_enabled: bool,
    /// Keep `<file>.bak` previous-generation copies on save.
    pub save_backups: bool,
    /// Snapshot + save online players on clean shutdown.
    pub save_on_shutdown: bool,
    /// Persist entities (villagers, tamed, named, ...) in snapshots.
    pub entity_persistence: bool,
    /// Refuse to start when another instance holds the data dir.
    pub world_lock: bool,
    /// Data directory (not a server.properties key; CLI/env/JNI).
    pub data_dir: PathBuf,
    /// How data_dir was chosen (for the startup log).
    pub data_dir_source: String,
    /// Port pinned by CLI (`velors 19133` / `--port`); survives
    /// /reload, unlike a server.properties edit.
    pub cli_port: Option<u16>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            server_name: "velors".into(),
            motd: "velors Server".into(),
            max_players: 20,
            online_mode: false,
            white_list: false,
            op_all_players: true,
            allow_cheats: true,
            level_name: "world".into(),
            world_seed: WORLD_SEED,
            seed_specified: false,
            seed_source: "default".into(),
            world_type: "vanilla".into(),
            gamemode: 0,
            force_gamemode: false,
            difficulty: 1,
            hardcore: false,
            view_distance: if cfg!(target_os = "android") { 4 } else { 6 }, // 072-perf phone defaults
            simulation_distance: 4,
            tick_rate: 20.0,
            spawn_protection: 0,
            max_world_size: 0,
            player_idle_timeout: 0,
            generation_enabled: true,
            structures_enabled: true,
            caves_enabled: true,
            ores_enabled: true,
            trees_enabled: true,
            decoration_enabled: true,
            mob_ai_enabled: true,
            mob_spawning_enabled: true,
            lighting_enabled: true,
            weather_enabled: true,
            autosave_enabled: true,
            entities_enabled: true,
            nether_enabled: true,
            end_enabled: true,
            plugins_enabled: true,
            datapacks_enabled: true,
            resource_packs_enabled: true,
            behavior_packs_enabled: true,
            pvp: true,
            hunger_enabled: true,
            fall_damage: true,
            fire_damage: true,
            drowning_damage: true,
            freeze_damage: true,
            natural_regeneration: true,
            keep_inventory: false,
            mob_griefing: true,
            do_mob_loot: true,
            do_tile_drops: true,
            do_entity_drops: true,
            tnt_explodes: true,
            respawn_blocks_explode: true,
            show_coordinates: false,
            show_death_messages: true,
            command_block_output: true,
            send_command_feedback: true,
            do_insomnia: true,
            do_daylight_cycle: true,
            do_weather_cycle: true,
            do_fire_tick: true,
            immediate_respawn: false,
            spawn_animals: true,
            spawn_monsters: true,
            spawn_npcs: true,
            natural_spawn_interval_ticks: 20,
            mob_cap_multiplier: if cfg!(target_os = "android") { 0.7 } else { 1.0 },
            random_tick_speed: 1,
            spawn_radius: 5,
            max_command_chain_length: 65536,
            weather_cycle_interval_ticks: 12000,
            allow_flight: true,
            chat_enabled: true,
            command_blocks_enabled: true,
            entity_visibility_distance: if cfg!(target_os = "android") { 64.0 } else { 96.0 },
            item_despawn_seconds: 300,
            log_level: "info".into(),
            log_color: true,
            log_timestamp: true,
            log_timestamp_format: "time".into(),
            log_threads: false,
            log_thread_ids: false,
            log_target: false,
            console_tty: true,
            console_enabled: true,
            max_packet_size: 1048576,
            initial_time_of_day: 6000,
            port: 19132,
            server_ip: String::new(),
            max_mtu: 1492,
            compression_enabled: true,
            compression_threshold: 1,
            session_timeout_seconds: 15,
            chunk_send_budget: 12,
            join_chunk_budget: 9,
            threads: 0,
            network_threads: 0,
            chunk_generation_threads: 0,
            entity_threads: 0,
            max_cached_chunks: if cfg!(target_os = "android") { 384 } else { 1024 },
            autosave_interval_seconds: 300,
            log_to_file: true,
            player_data_saving: true,
            crash_reports_enabled: true,
            save_backups: true,
            save_on_shutdown: true,
            entity_persistence: true,
            world_lock: true,
            data_dir: PathBuf::from("."),
            data_dir_source: "working directory".into(),
            cli_port: None,
        }
    }
}

/// (section, key, comment) for every server.properties entry.
pub const PROPERTIES: &[(&str, &str, &str)] = &[
    ("Server identity & access", "server-name", "Name shown in the server list / StartGame world name."),
    ("Server identity & access", "motd", "Message of the day shown under the server name."),
    ("Server identity & access", "max-players", "Maximum simultaneous players; extra logins are refused."),
    ("Server identity & access", "online-mode", "Xbox Live authentication. NOT implemented yet: true only logs a warning, logins stay offline."),
    ("Server identity & access", "white-list", "Only players in whitelist.txt (or ops) may join."),
    ("Server identity & access", "op-all-players", "Give every joining player operator permission (handy for a private phone server)."),
    ("Server identity & access", "allow-cheats", "Allow operator commands from in-game chat (false = ops only via console/files)."),
    ("World", "level-name", "World folder name under worlds/ (autosave snapshot lives there)."),
    ("World", "level-seed", "World generation seed. Empty = random i64 seed for a new world, persisted in worlds/<level-name>/seed.txt and reused on later starts (delete seed.txt + keep empty for a fresh random world). A value (number, or text hashed like vanilla) pins that exact world. Changing it needs a restart + fresh chunks."),
    ("World", "level-type", "vanilla | flat | void. Flat = bedrock/dirt/grass plains, void = empty + spawn platform."),
    ("World", "gamemode", "Default game mode: survival|creative|adventure|spectator (or 0-3)."),
    ("World", "force-gamemode", "Force the default gamemode on every join, ignoring the saved one."),
    ("World", "difficulty", "peaceful|easy|normal|hard (or 0-3). Peaceful also stops hostile spawning."),
    ("World", "hardcore", "Hardcore flag sent to clients (death handling is not hardcore yet)."),
    ("World", "view-distance", "Chunk radius sent to clients (clamped 2-32). Higher = more RAM/bandwidth."),
    ("World", "simulation-distance", "Chunk radius around players where mobs tick / spawn (clamped 2-32)."),
    ("World", "tick-rate", "Game ticks per second (vanilla 20)."),
    ("World", "spawn-protection", "Radius around world spawn where non-ops cannot break/place blocks (0=off)."),
    ("World", "max-world-size", "Initial world-border diameter in blocks (0 = vanilla huge border)."),
    ("World", "player-idle-timeout", "Kick players idle this many minutes (0 = never)."),
    ("Modules (modular toggles)", "generation-enabled", "Master terrain generation. Off = flat world (void if level-type=void)."),
    ("Modules (modular toggles)", "structures-enabled", "Villages, temples, strongholds, dungeons and other structures."),
    ("Modules (modular toggles)", "caves-enabled", "Cave carvers, density caves, cheese chambers, cave-biome decoration."),
    ("Modules (modular toggles)", "ores-enabled", "Ore veins/batches and amethyst geodes underground."),
    ("Modules (modular toggles)", "trees-enabled", "Trees and giant mushrooms during decoration."),
    ("Modules (modular toggles)", "decoration-enabled", "Surface plants: grass, flowers, coral, kelp, snow layers, cactus..."),
    ("Modules (modular toggles)", "mob-ai-enabled", "Mob AI ticking. Off = mobs freeze (no movement, targeting or attacks)."),
    ("Modules (modular toggles)", "mob-spawning-enabled", "Natural mob spawning (also gated by gamerule domobspawning)."),
    ("Modules (modular toggles)", "lighting-enabled", "Light-level calculation for spawning. Off = everywhere counts as full daylight."),
    ("Modules (modular toggles)", "weather-enabled", "Weather system. Off = weather locked to clear, /weather refused."),
    ("Modules (modular toggles)", "autosave-enabled", "Periodic autosave snapshot to worlds/<level-name>/."),
    ("Modules (modular toggles)", "entities-enabled", "Item/projectile/XP-orb entity ticking (mob AI has its own toggle)."),
    ("Modules (modular toggles)", "nether-enabled", "Nether dimension. Off = nether chunks generate as void."),
    ("Modules (modular toggles)", "end-enabled", "The End dimension. Off = end chunks generate as void."),
    ("Modules (modular toggles)", "plugins-enabled", "Load plugins from plugins/ at startup (Rust/Python/Go/PHP, see docs/PLUGINS.md). Manage with /plugins."),
    ("Modules (modular toggles)", "datapacks-enabled", "Scan datapacks/ at startup/reload (datapack loading is a later phase)."),
    ("Modules (modular toggles)", "resource-packs-enabled", "Scan resource_packs/ at startup/reload (pack sending is a later phase)."),
    ("Modules (modular toggles)", "behavior-packs-enabled", "Scan behavior_packs/ at startup/reload (pack loading is a later phase)."),
    ("Gameplay", "pvp", "Players can damage each other (also gamerule pvp)."),
    ("Gameplay", "hunger-enabled", "Hunger/saturation drain and starvation. Off = hunger stays full."),
    ("Gameplay", "fall-damage", "Fall damage (also gamerule falldamage)."),
    ("Gameplay", "fire-damage", "Fire/lava damage gamerule (firedamage)."),
    ("Gameplay", "drowning-damage", "Drowning damage gamerule (drowningdamage)."),
    ("Gameplay", "freeze-damage", "Powder-snow freeze damage gamerule (freezedamage)."),
    ("Gameplay", "natural-regeneration", "Health regen from a full hunger bar (gamerule naturalregeneration)."),
    ("Gameplay", "keep-inventory", "Keep inventory on death (gamerule keepinventory)."),
    ("Gameplay", "mob-griefing", "Mobs may modify blocks, e.g. creeper explosions (gamerule mobgriefing)."),
    ("Gameplay", "do-mob-loot", "Mobs drop loot on death (gamerule domobloot)."),
    ("Gameplay", "do-tile-drops", "Blocks drop items when broken (gamerule dotiledrops)."),
    ("Gameplay", "do-entity-drops", "Non-mob entities drop items (gamerule doentitydrops)."),
    ("Gameplay", "tnt-explodes", "TNT can explode (gamerule tntexplodes)."),
    ("Gameplay", "respawn-blocks-explode", "Beds/anchors explode in wrong dimensions (gamerule respawnblocksexplode)."),
    ("Gameplay", "show-coordinates", "Show coordinates to players (gamerule showcoordinates)."),
    ("Gameplay", "show-death-messages", "Broadcast death messages (gamerule showdeathmessages)."),
    ("Gameplay", "command-block-output", "Command blocks report output (gamerule commandblockoutput)."),
    ("Gameplay", "send-command-feedback", "Commands send feedback to the sender (gamerule sendcommandfeedback)."),
    ("Gameplay", "do-insomnia", "Phantoms spawn for sleepless players (gamerule doinsomnia)."),
    ("Gameplay", "do-daylight-cycle", "Time of day advances (gamerule dodaylightcycle)."),
    ("Gameplay", "do-weather-cycle", "Weather changes on its own (gamerule doweathercycle)."),
    ("Gameplay", "do-fire-tick", "Fire spreads and burns out (gamerule dofiretick)."),
    ("Gameplay", "immediate-respawn", "Skip the death screen (gamerule doimmediaterespawn)."),
    ("Gameplay", "spawn-animals", "Natural spawning includes passive animals."),
    ("Gameplay", "spawn-monsters", "Natural spawning includes hostile monsters."),
    ("Gameplay", "spawn-npcs", "Natural spawning includes villagers/NPCs."),
    ("Gameplay", "natural-spawn-interval-ticks", "Ticks between natural-spawn attempts (20 = once per second)."),
    ("Gameplay", "mob-cap-multiplier", "Scales how many mobs natural spawning may add per attempt (0.1-10)."),
    ("Gameplay", "random-tick-speed", "Random block ticks per chunk section (gamerule randomtickspeed)."),
    ("Gameplay", "spawn-radius", "Respawn scatter radius around world spawn (gamerule spawnradius)."),
    ("Gameplay", "max-command-chain-length", "Max chained commands (gamerule maxcommandchainlength)."),
    ("Gameplay", "weather-cycle-interval-ticks", "Ticks between automatic weather changes (12000 = 10 minutes)."),
    ("Gameplay", "allow-flight", "Allow flight-like movement; false tightens movement correction for survival players."),
    ("Gameplay", "chat-enabled", "Player chat messages are broadcast (commands still work when off)."),
    ("Gameplay", "command-blocks-enabled", "Command blocks may be placed/used by operators."),
    ("Gameplay", "entity-visibility-distance", "Distance in blocks at which mobs are shown to players (hidden beyond +16)."),
    ("Gameplay", "item-despawn-seconds", "Seconds before dropped items despawn (vanilla 300; 0 = never)."),
    ("Storage & logging", "log-level", "Minimum log level: trace|debug|info|warn|error|off. VELORS_LOG/RUST_LOG env overrides."),
    ("Storage & logging", "log-color", "Coloured console output (auto-off when stdout is not a TTY or NO_COLOR is set)."),
    ("Storage & logging", "log-timestamp", "Timestamp in console log lines."),
    ("Storage & logging", "log-timestamp-format", "time (HH:MM:SS, Pumpkin) | datetime (YYYY-MM-DD HH:MM:SS) | none."),
    ("Storage & logging", "log-threads", "Show the calling thread name in log lines (Pumpkin default: off)."),
    ("Storage & logging", "log-thread-ids", "Show ThreadId(nn) in log lines (Pumpkin default: off)."),
    ("Storage & logging", "log-target", "Show the module/target in log lines, dim (Pumpkin default: off)."),
    ("Storage & logging", "console-tty", "Interactive rustyline console ($ prompt, tab completion) when stdin is a TTY; false = plain stdin lines (panels)."),
    ("Storage & logging", "console-enabled", "Accept console commands at all (false disables console input)."),
    ("Network", "max-packet-size", "Largest accepted game packet in bytes; bigger packets are dropped."),
    ("World", "initial-time-of-day", "Time of day at startup (0-23999; 6000 = noon)."),
    ("Network", "server-port", "UDP port to listen on. Changing it needs a restart."),
    ("Network", "server-ip", "Bind address; empty = all interfaces (0.0.0.0). Needs a restart."),
    ("Network", "max-mtu", "RakNet MTU ceiling negotiated with clients (400-65535)."),
    ("Network", "network-compression-enabled", "Deflate game batches after NetworkSettings (Bedrock standard)."),
    ("Network", "network-compression-threshold", "Compression threshold advertised to clients (bytes)."),
    ("Network", "session-timeout-seconds", "Drop sessions with no datagram for this many seconds."),
    ("Network", "chunk-send-budget", "Chunks generated+sent per player per tick while streaming."),
    ("Network", "join-chunk-budget", "Chunks sent immediately during join before PLAYER_SPAWN."),
    ("Threads & performance", "worker-threads", "General worker pool size (0 = all cores). Needs a restart."),
    ("Threads & performance", "network-threads", "Tokio network runtime threads (0 = auto, clamped 2-8). Needs a restart."),
    ("Threads & performance", "chunk-generation-threads", "Rayon pool for chunk generation/encoding (0 = worker-threads). Needs a restart."),
    ("Threads & performance", "entity-threads", "Rayon pool for per-dimension entity ticking (0 = worker-threads). Needs a restart."),
    ("Threads & performance", "max-cached-chunks", "Generated-chunk cache size before it is flushed."),
    ("Storage & logging", "autosave-interval-seconds", "Seconds between autosave snapshots (when autosave-enabled; 0 = no periodic autosave)."),
    ("Storage & logging", "log-to-file", "Also write logs/latest.log ([LEVEL] message, ANSI stripped, previous run gzipped to logs/YYYY-MM-DD-N.log.gz)."),
    ("Storage & logging", "player-data-saving", "Write players/<name>.txt when a player leaves."),
    ("Storage & logging", "crash-reports-enabled", "Write crash-reports/crash-<time>.txt on panic."),
    ("Storage & logging", "save-backups", "Keep the previous generation of every save file as <file>.bak; a torn/corrupt save is healed from it on load."),
    ("Storage & logging", "save-on-shutdown", "Write a world snapshot and save online players on clean shutdown (stop / Ctrl-C)."),
    ("Storage & logging", "entity-persistence", "Persist villagers, tamed/named/leashed/saddled and structure mobs in world snapshots (plain natural spawns still despawn)."),
    ("Storage & logging", "world-lock", "Refuse to start if another velors instance already holds this data directory (velors.lock); prevents two servers corrupting one world."),
];

/// Properties whose new value only fully applies after a restart.
pub const RESTART_PROPERTIES: &[&str] = &[
    "chunk-generation-threads",
    "entity-threads",
    // Changing level-name live would split the loaded world from
    // the snapshot folder; it needs a restart like the seed.
    "level-name",
    "level-seed",
    "level-type",
    "max-mtu",
    "network-threads",
    "server-ip",
    "server-port",
    "worker-threads",
];

impl Config {
    pub fn gen_options(&self) -> GenOptions {
        GenOptions {
            generation: self.generation_enabled,
            structures: self.structures_enabled,
            caves: self.caves_enabled,
            ores: self.ores_enabled,
            trees: self.trees_enabled,
            decoration: self.decoration_enabled,
            flat: self.world_type == "flat",
            void: self.world_type == "void",
        }
    }
    pub fn properties_path(&self) -> PathBuf {
        self.data_dir.join("server.properties")
    }
    /// worlds/<level-name>/ (level_name is sanitised to one safe
    /// component in clamp(), so this cannot escape data_dir).
    pub fn world_dir(&self) -> PathBuf {
        self.data_dir.join("worlds").join(&self.level_name)
    }
    pub fn players_dir(&self) -> PathBuf {
        self.data_dir.join("players")
    }
    /// Atomic-write options honouring save-backups.
    pub fn atomic_options(&self) -> persistence::AtomicOptions {
        persistence::AtomicOptions { backup: self.save_backups }
    }
    /// Current value of a property as written in server.properties.
    pub fn value_of(&self, key: &str) -> Option<String> {
        Some(match key {
            "server-name" => self.server_name.clone(),
            "motd" => self.motd.clone(),
            "max-players" => self.max_players.to_string(),
            "online-mode" => self.online_mode.to_string(),
            "white-list" => self.white_list.to_string(),
            "op-all-players" => self.op_all_players.to_string(),
            "allow-cheats" => self.allow_cheats.to_string(),
            "level-name" => self.level_name.clone(),
            "level-seed" => if self.seed_specified {
                self.world_seed.to_string()
            } else {
                String::new()
            },
            "level-type" => self.world_type.clone(),
            "gamemode" => gamemode_name(self.gamemode).to_string(),
            "force-gamemode" => self.force_gamemode.to_string(),
            "difficulty" => difficulty_name(self.difficulty).to_string(),
            "hardcore" => self.hardcore.to_string(),
            "view-distance" => self.view_distance.to_string(),
            "simulation-distance" => self.simulation_distance.to_string(),
            "tick-rate" => self.tick_rate.to_string(),
            "spawn-protection" => self.spawn_protection.to_string(),
            "max-world-size" => self.max_world_size.to_string(),
            "player-idle-timeout" => self.player_idle_timeout.to_string(),
            "generation-enabled" => self.generation_enabled.to_string(),
            "structures-enabled" => self.structures_enabled.to_string(),
            "caves-enabled" => self.caves_enabled.to_string(),
            "ores-enabled" => self.ores_enabled.to_string(),
            "trees-enabled" => self.trees_enabled.to_string(),
            "decoration-enabled" => self.decoration_enabled.to_string(),
            "mob-ai-enabled" => self.mob_ai_enabled.to_string(),
            "mob-spawning-enabled" => self.mob_spawning_enabled.to_string(),
            "lighting-enabled" => self.lighting_enabled.to_string(),
            "weather-enabled" => self.weather_enabled.to_string(),
            "autosave-enabled" => self.autosave_enabled.to_string(),
            "entities-enabled" => self.entities_enabled.to_string(),
            "nether-enabled" => self.nether_enabled.to_string(),
            "end-enabled" => self.end_enabled.to_string(),
            "plugins-enabled" => self.plugins_enabled.to_string(),
            "datapacks-enabled" => self.datapacks_enabled.to_string(),
            "resource-packs-enabled" => self.resource_packs_enabled.to_string(),
            "behavior-packs-enabled" => self.behavior_packs_enabled.to_string(),
            "pvp" => self.pvp.to_string(),
            "hunger-enabled" => self.hunger_enabled.to_string(),
            "fall-damage" => self.fall_damage.to_string(),
            "fire-damage" => self.fire_damage.to_string(),
            "drowning-damage" => self.drowning_damage.to_string(),
            "freeze-damage" => self.freeze_damage.to_string(),
            "natural-regeneration" => self.natural_regeneration.to_string(),
            "keep-inventory" => self.keep_inventory.to_string(),
            "mob-griefing" => self.mob_griefing.to_string(),
            "do-mob-loot" => self.do_mob_loot.to_string(),
            "do-tile-drops" => self.do_tile_drops.to_string(),
            "do-entity-drops" => self.do_entity_drops.to_string(),
            "tnt-explodes" => self.tnt_explodes.to_string(),
            "respawn-blocks-explode" => self.respawn_blocks_explode.to_string(),
            "show-coordinates" => self.show_coordinates.to_string(),
            "show-death-messages" => self.show_death_messages.to_string(),
            "command-block-output" => self.command_block_output.to_string(),
            "send-command-feedback" => self.send_command_feedback.to_string(),
            "do-insomnia" => self.do_insomnia.to_string(),
            "do-daylight-cycle" => self.do_daylight_cycle.to_string(),
            "do-weather-cycle" => self.do_weather_cycle.to_string(),
            "do-fire-tick" => self.do_fire_tick.to_string(),
            "immediate-respawn" => self.immediate_respawn.to_string(),
            "spawn-animals" => self.spawn_animals.to_string(),
            "spawn-monsters" => self.spawn_monsters.to_string(),
            "spawn-npcs" => self.spawn_npcs.to_string(),
            "natural-spawn-interval-ticks" => self.natural_spawn_interval_ticks.to_string(),
            "mob-cap-multiplier" => self.mob_cap_multiplier.to_string(),
            "random-tick-speed" => self.random_tick_speed.to_string(),
            "spawn-radius" => self.spawn_radius.to_string(),
            "max-command-chain-length" => self.max_command_chain_length.to_string(),
            "weather-cycle-interval-ticks" => self.weather_cycle_interval_ticks.to_string(),
            "allow-flight" => self.allow_flight.to_string(),
            "chat-enabled" => self.chat_enabled.to_string(),
            "command-blocks-enabled" => self.command_blocks_enabled.to_string(),
            "entity-visibility-distance" => self.entity_visibility_distance.to_string(),
            "item-despawn-seconds" => self.item_despawn_seconds.to_string(),
            "log-level" => self.log_level.clone(),
            "log-color" => self.log_color.to_string(),
            "log-timestamp" => self.log_timestamp.to_string(),
            "log-timestamp-format" => self.log_timestamp_format.clone(),
            "log-threads" => self.log_threads.to_string(),
            "log-thread-ids" => self.log_thread_ids.to_string(),
            "log-target" => self.log_target.to_string(),
            "console-tty" => self.console_tty.to_string(),
            "console-enabled" => self.console_enabled.to_string(),
            "max-packet-size" => self.max_packet_size.to_string(),
            "initial-time-of-day" => self.initial_time_of_day.to_string(),
            "server-port" => self.port.to_string(),
            "server-ip" => self.server_ip.clone(),
            "max-mtu" => self.max_mtu.to_string(),
            "network-compression-enabled" => self.compression_enabled.to_string(),
            "network-compression-threshold" => self.compression_threshold.to_string(),
            "session-timeout-seconds" => self.session_timeout_seconds.to_string(),
            "chunk-send-budget" => self.chunk_send_budget.to_string(),
            "join-chunk-budget" => self.join_chunk_budget.to_string(),
            "worker-threads" => self.threads.to_string(),
            "network-threads" => self.network_threads.to_string(),
            "chunk-generation-threads" => self.chunk_generation_threads.to_string(),
            "entity-threads" => self.entity_threads.to_string(),
            "max-cached-chunks" => self.max_cached_chunks.to_string(),
            "autosave-interval-seconds" => self.autosave_interval_seconds.to_string(),
            "log-to-file" => self.log_to_file.to_string(),
            "player-data-saving" => self.player_data_saving.to_string(),
            "crash-reports-enabled" => self.crash_reports_enabled.to_string(),
            "save-backups" => self.save_backups.to_string(),
            "save-on-shutdown" => self.save_on_shutdown.to_string(),
            "entity-persistence" => self.entity_persistence.to_string(),
            "world-lock" => self.world_lock.to_string(),
            _ => return None,
        })
    }

    /// Apply one `key=value` pair. Unknown keys and bad values are
    /// errors (reported to the operator), never silently ignored.
    pub fn apply(&mut self, key: &str, value: &str) -> Result<(), String> {
        let key = canonical_key(key);
        let v = value.trim();
        match key {
            "server-name" => { self.server_name = v.to_string(); }
            "motd" => { self.motd = v.to_string(); }
            "max-players" => { self.max_players = v.parse().map_err(|_| bad(key, v, "u32"))?; }
            "online-mode" => { self.online_mode = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "white-list" => { self.white_list = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "op-all-players" => { self.op_all_players = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "allow-cheats" => { self.allow_cheats = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "level-name" => { self.level_name = v.to_string(); }
            "level-seed" => {
                let v = v.trim();
                if v.is_empty() {
                    // Vanilla: empty level-seed = random seed.
                    // Roll the random i64 at parse time;
                    // resolve_world_seed() then either replaces
                    // it with the persisted seed of an existing
                    // world or persists this roll for a new one.
                    self.world_seed = Self::random_seed_i64();
                    self.seed_specified = false;
                    self.seed_source = "random".into();
                } else {
                    // Numeric seed as-is; text seed hashed with
                    // Java String.hashCode, like vanilla.
                    self.world_seed = v.parse::<i64>().unwrap_or_else(|_| {
                        let mut h: i32 = 0;
                        for u in v.encode_utf16() {
                            h = h.wrapping_mul(31).wrapping_add(u as i32);
                        }
                        h as i64
                    });
                    self.seed_specified = true;
                    self.seed_source = "manual".into();
                }
            }
            "level-type" => { self.world_type = match v.to_ascii_lowercase().as_str() {
                "vanilla" | "normal" | "default" => "vanilla".into(),
                "flat" | "superflat" => "flat".into(),
                "void" | "empty" => "void".into(),
                _ => return Err(bad(key, v, "vanilla|flat|void")),
            }; }
            "gamemode" => { self.gamemode = parse_gamemode(v).ok_or_else(|| bad(key, v, "survival|creative|adventure|spectator"))?; }
            "force-gamemode" => { self.force_gamemode = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "difficulty" => { self.difficulty = parse_difficulty(v).ok_or_else(|| bad(key, v, "peaceful|easy|normal|hard"))?; }
            "hardcore" => { self.hardcore = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "view-distance" => { self.view_distance = v.parse().map_err(|_| bad(key, v, "i32"))?; }
            "simulation-distance" => { self.simulation_distance = v.parse().map_err(|_| bad(key, v, "i32"))?; }
            "tick-rate" => { self.tick_rate = v.parse().map_err(|_| bad(key, v, "f64"))?; }
            "spawn-protection" => { self.spawn_protection = v.parse().map_err(|_| bad(key, v, "i32"))?; }
            "max-world-size" => { self.max_world_size = v.parse().map_err(|_| bad(key, v, "i32"))?; }
            "player-idle-timeout" => { self.player_idle_timeout = v.parse().map_err(|_| bad(key, v, "i64"))?; }
            "generation-enabled" => { self.generation_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "structures-enabled" => { self.structures_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "caves-enabled" => { self.caves_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "ores-enabled" => { self.ores_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "trees-enabled" => { self.trees_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "decoration-enabled" => { self.decoration_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "mob-ai-enabled" => { self.mob_ai_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "mob-spawning-enabled" => { self.mob_spawning_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "lighting-enabled" => { self.lighting_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "weather-enabled" => { self.weather_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "autosave-enabled" => { self.autosave_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "entities-enabled" => { self.entities_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "nether-enabled" => { self.nether_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "end-enabled" => { self.end_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "plugins-enabled" => { self.plugins_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "datapacks-enabled" => { self.datapacks_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "resource-packs-enabled" => { self.resource_packs_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "behavior-packs-enabled" => { self.behavior_packs_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "pvp" => { self.pvp = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "hunger-enabled" => { self.hunger_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "fall-damage" => { self.fall_damage = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "fire-damage" => { self.fire_damage = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "drowning-damage" => { self.drowning_damage = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "freeze-damage" => { self.freeze_damage = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "natural-regeneration" => { self.natural_regeneration = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "keep-inventory" => { self.keep_inventory = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "mob-griefing" => { self.mob_griefing = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "do-mob-loot" => { self.do_mob_loot = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "do-tile-drops" => { self.do_tile_drops = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "do-entity-drops" => { self.do_entity_drops = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "tnt-explodes" => { self.tnt_explodes = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "respawn-blocks-explode" => { self.respawn_blocks_explode = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "show-coordinates" => { self.show_coordinates = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "show-death-messages" => { self.show_death_messages = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "command-block-output" => { self.command_block_output = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "send-command-feedback" => { self.send_command_feedback = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "do-insomnia" => { self.do_insomnia = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "do-daylight-cycle" => { self.do_daylight_cycle = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "do-weather-cycle" => { self.do_weather_cycle = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "do-fire-tick" => { self.do_fire_tick = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "immediate-respawn" => { self.immediate_respawn = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "spawn-animals" => { self.spawn_animals = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "spawn-monsters" => { self.spawn_monsters = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "spawn-npcs" => { self.spawn_npcs = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "natural-spawn-interval-ticks" => { self.natural_spawn_interval_ticks = v.parse().map_err(|_| bad(key, v, "u64"))?; }
            "mob-cap-multiplier" => { self.mob_cap_multiplier = v.parse().map_err(|_| bad(key, v, "f64"))?; }
            "random-tick-speed" => { self.random_tick_speed = v.parse().map_err(|_| bad(key, v, "i64"))?; }
            "spawn-radius" => { self.spawn_radius = v.parse().map_err(|_| bad(key, v, "i64"))?; }
            "max-command-chain-length" => { self.max_command_chain_length = v.parse().map_err(|_| bad(key, v, "i64"))?; }
            "weather-cycle-interval-ticks" => { self.weather_cycle_interval_ticks = v.parse().map_err(|_| bad(key, v, "u64"))?; }
            "allow-flight" => { self.allow_flight = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "chat-enabled" => { self.chat_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "command-blocks-enabled" => { self.command_blocks_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "entity-visibility-distance" => { self.entity_visibility_distance = v.parse().map_err(|_| bad(key, v, "f64"))?; }
            "item-despawn-seconds" => { self.item_despawn_seconds = v.parse().map_err(|_| bad(key, v, "u64"))?; }
            "log-level" => { self.log_level = v.to_string(); }
            "log-color" => { self.log_color = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "log-timestamp" => { self.log_timestamp = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "log-timestamp-format" => { self.log_timestamp_format = match v.to_ascii_lowercase().as_str() {
                "time" | "datetime" | "none" => v.to_ascii_lowercase(),
                _ => return Err(bad(key, v, "time|datetime|none")),
            }; }
            "log-threads" => { self.log_threads = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "log-thread-ids" => { self.log_thread_ids = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "log-target" => { self.log_target = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "console-tty" => { self.console_tty = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "console-enabled" => { self.console_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "max-packet-size" => { self.max_packet_size = v.parse().map_err(|_| bad(key, v, "usize"))?; }
            "initial-time-of-day" => { self.initial_time_of_day = v.parse().map_err(|_| bad(key, v, "i64"))?; }
            "server-port" => { self.port = v.parse().map_err(|_| bad(key, v, "u16"))?; }
            "server-ip" => { self.server_ip = v.to_string(); }
            "max-mtu" => { self.max_mtu = v.parse().map_err(|_| bad(key, v, "u16"))?; }
            "network-compression-enabled" => { self.compression_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "network-compression-threshold" => { self.compression_threshold = v.parse().map_err(|_| bad(key, v, "u16"))?; }
            "session-timeout-seconds" => { self.session_timeout_seconds = v.parse().map_err(|_| bad(key, v, "u64"))?; }
            "chunk-send-budget" => { self.chunk_send_budget = v.parse().map_err(|_| bad(key, v, "usize"))?; }
            "join-chunk-budget" => { self.join_chunk_budget = v.parse().map_err(|_| bad(key, v, "usize"))?; }
            "worker-threads" => { self.threads = v.parse().map_err(|_| bad(key, v, "usize"))?; }
            "network-threads" => { self.network_threads = v.parse().map_err(|_| bad(key, v, "usize"))?; }
            "chunk-generation-threads" => { self.chunk_generation_threads = v.parse().map_err(|_| bad(key, v, "usize"))?; }
            "entity-threads" => { self.entity_threads = v.parse().map_err(|_| bad(key, v, "usize"))?; }
            "max-cached-chunks" => { self.max_cached_chunks = v.parse().map_err(|_| bad(key, v, "usize"))?; }
            "autosave-interval-seconds" => { self.autosave_interval_seconds = v.parse().map_err(|_| bad(key, v, "u64"))?; }
            "log-to-file" => { self.log_to_file = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "player-data-saving" => { self.player_data_saving = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "crash-reports-enabled" => { self.crash_reports_enabled = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "save-backups" => { self.save_backups = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "save-on-shutdown" => { self.save_on_shutdown = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "entity-persistence" => { self.entity_persistence = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            "world-lock" => { self.world_lock = parse_bool(v).ok_or_else(|| bad(key, v, "true|false"))?; }
            _ => return Err(format!("unknown property '{}'", key)),
        }
        self.clamp();
        Ok(())
    }

    fn clamp(&mut self) {
        self.max_players = self.max_players.clamp(1, 1000);
        self.view_distance = self.view_distance.clamp(2, 32);
        self.simulation_distance = self.simulation_distance.clamp(2, 32);
        // "NaN"/"inf" parse as f64; a NaN tick-rate used to reach
        // Duration::from_secs_f64 in the tick loop and panic.
        if !self.tick_rate.is_finite() {
            self.tick_rate = 20.0;
        }
        self.tick_rate = self.tick_rate.clamp(1.0, 100.0);
        self.max_mtu = self.max_mtu.clamp(400, 65535);
        if !self.mob_cap_multiplier.is_finite() {
            self.mob_cap_multiplier = 1.0;
        }
        self.mob_cap_multiplier = self.mob_cap_multiplier.clamp(0.1, 10.0);
        if !self.entity_visibility_distance.is_finite() {
            self.entity_visibility_distance = 96.0;
        }
        self.entity_visibility_distance =
            self.entity_visibility_distance.clamp(16.0, 512.0);
        self.gamemode = self.gamemode.clamp(0, 3);
        self.difficulty = self.difficulty.clamp(0, 3);
        self.spawn_protection = self.spawn_protection.max(0);
        self.max_world_size = self.max_world_size.max(0);
        self.player_idle_timeout = self.player_idle_timeout.max(0);
        self.random_tick_speed = self.random_tick_speed.clamp(0, 10000);
        self.spawn_radius = self.spawn_radius.clamp(0, 1000);
        self.max_command_chain_length =
            self.max_command_chain_length.max(0);
        self.initial_time_of_day =
            self.initial_time_of_day.rem_euclid(24000);
        self.max_packet_size =
            self.max_packet_size.clamp(1024, 64 * 1024 * 1024);
        self.session_timeout_seconds =
            self.session_timeout_seconds.clamp(1, 3600);
        // 0 = periodic autosave off (tick_autosave); cap the rest.
        self.autosave_interval_seconds =
            self.autosave_interval_seconds.min(86400);
        // Absurd thread counts fail pool creation / exhaust memory.
        self.threads = self.threads.min(256);
        self.network_threads = self.network_threads.min(256);
        self.chunk_generation_threads =
            self.chunk_generation_threads.min(256);
        self.entity_threads = self.entity_threads.min(256);
        self.natural_spawn_interval_ticks =
            self.natural_spawn_interval_ticks.max(1);
        self.weather_cycle_interval_ticks =
            self.weather_cycle_interval_ticks.max(20);
        // Minimums guard existing installs whose server.properties
        // still carries the old 2/9 budgets: at those rates the
        // client sat on a black loading screen with no movement
        // controls while chunks trickled in (0.6.2 regression).
        self.chunk_send_budget = self.chunk_send_budget.clamp(12, 64);
        self.join_chunk_budget = self.join_chunk_budget.clamp(9, 128);
        self.max_cached_chunks = self.max_cached_chunks.max(16);
        // level-name becomes a folder name: exactly one safe
        // component. ".." used to escape worlds/ into the data
        // directory itself; "CON"/trailing dots break on Windows.
        self.level_name =
            persistence::safe_component(self.level_name.trim(), "world");
        // Newlines in identity strings would corrupt the rendered
        // server.properties and the server-list ping.
        for text in [&mut self.server_name, &mut self.motd] {
            *text = text
                .chars()
                .filter(|c| !c.is_control())
                .collect::<String>()
                .trim()
                .to_string();
        }
        if self.server_name.is_empty() {
            self.server_name = "velors".into();
        }
    }

    /// Parse server.properties text; returns per-line errors.
    pub fn apply_properties_text(&mut self, text: &str) -> Vec<String> {
        let mut errors = Vec::new();
        for (i, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                errors.push(format!("line {}: expected key=value", i + 1));
                continue;
            };
            if let Err(e) = self.apply(k.trim(), v) {
                errors.push(format!("line {}: {}", i + 1, e));
            }
        }
        errors
    }

    /// Render the full commented default server.properties.
    pub fn render_properties(&self) -> String {
        let mut out = String::new();
        out.push_str("# velors server.properties\n");
        out.push_str(&format!(
            "# velors {} - Minecraft Bedrock {} (protocol {})\n",
            SOFTWARE_VERSION, MINECRAFT_VERSION, PROTOCOL_VERSION));
        out.push_str("# Edit a value, then run /reload in game or `reload` in the console.\n");
        out.push_str("# Properties marked (restart) only fully apply after a restart.\n");
        let mut section = "";
        for (sec, key, comment) in PROPERTIES {
            if *sec != section {
                section = sec;
                out.push_str(&format!("\n# ===== {} =====\n", sec));
            }
            let restart = if RESTART_PROPERTIES.contains(key) {
                " (restart)"
            } else { "" };
            out.push_str(&format!("# {}{}\n", comment, restart));
            out.push_str(&format!("{}={}\n", key,
                self.value_of(key).unwrap_or_default()));
        }
        out
    }
}


fn bad(key: &str, v: &str, want: &str) -> String {
    format!("{}: '{}' is not a valid {} value", key, v, want)
}
fn parse_bool(v: &str) -> Option<bool> {
    match v.to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" => Some(true),
        "false" | "no" | "off" | "0" => Some(false),
        _ => None,
    }
}
pub fn parse_gamemode(v: &str) -> Option<i32> {
    match v.to_ascii_lowercase().as_str() {
        "survival" | "s" | "0" => Some(0),
        "creative" | "c" | "1" => Some(1),
        "adventure" | "a" | "2" => Some(2),
        "spectator" | "3" => Some(3),
        _ => None,
    }
}
pub fn gamemode_name(m: i32) -> &'static str {
    match m { 1 => "creative", 2 => "adventure", 3 => "spectator",
              _ => "survival" }
}
pub fn parse_difficulty(v: &str) -> Option<i32> {
    match v.to_ascii_lowercase().as_str() {
        "peaceful" | "p" | "0" => Some(0),
        "easy" | "e" | "1" => Some(1),
        "normal" | "n" | "2" => Some(2),
        "hard" | "h" | "3" => Some(3),
        _ => None,
    }
}
pub fn difficulty_name(d: i32) -> &'static str {
    match d { 0 => "peaceful", 2 => "normal", 3 => "hard", _ => "easy" }
}

fn canonical_key(key: &str) -> &str {
    match key {
        "seed" => "level-seed",
        "world-seed" => "level-seed",
        "default-gamemode" => "gamemode",
        "game-mode" => "gamemode",
        "port" => "server-port",
        "threads" => "worker-threads",
        "whitelist" => "white-list",
        "modules.generation" => "generation-enabled",
        "enable-generation" => "generation-enabled",
        "modules.structures" => "structures-enabled",
        "modules.caves" => "caves-enabled",
        "modules.ores" => "ores-enabled",
        "modules.trees" => "trees-enabled",
        "modules.mob-ai" => "mob-ai-enabled",
        "mob-ai" => "mob-ai-enabled",
        "modules.spawning" => "mob-spawning-enabled",
        "spawning-enabled" => "mob-spawning-enabled",
        "modules.lighting" => "lighting-enabled",
        "modules.weather" => "weather-enabled",
        "modules.autosave" => "autosave-enabled",
        "mtu" => "max-mtu",
        "max-view-distance" => "view-distance",
        "world-type" => "level-type",
        "generator" => "level-type",
        other => other,
    }
}


// ---------------------------------------------------------------------------
// Data-directory layout
// ---------------------------------------------------------------------------

/// (folder, README text) created on every startup when missing.
pub const LAYOUT_FOLDERS: &[(&str, &str)] = &[
    ("plugins",
     "# plugins/\n\nDrop velors plugins here: one folder per plugin \
      with velors-plugin.toml (Rust native, or Python/Go/PHP \
      subprocess). Loaded at startup; manage in-game or from the \
      console with /plugins [list|info|enable|disable|reload]. \
      Examples: examples/plugins/ in the repo. Docs: docs/PLUGINS.md. \
      Disable with plugins-enabled=false.\n"),
    ("datapacks",
     "# datapacks/\n\nMinecraft data packs (functions, loot tables, \
      recipes). Scanned at startup and on /reload; loading lands in \
      a later phase. Disable scanning with datapacks-enabled=false.\n"),
    ("resource_packs",
     "# resource_packs/\n\nBedrock resource packs (.mcpack or unpacked \
      folders with manifest.json) to send to joining clients. \
      Scanned at startup and on /reload; sending lands in a later \
      phase. Disable with resource-packs-enabled=false.\n"),
    ("behavior_packs",
     "# behavior_packs/\n\nBedrock behavior packs (.mcpack or unpacked \
      folders with manifest.json): custom entities, items, blocks. \
      Scanned at startup and on /reload; loading lands in a later \
      phase. Disable with behavior-packs-enabled=false.\n"),
    ("worlds",
     "# worlds/\n\nOne folder per world (level-name in \
      server.properties). Autosave snapshots are written to \
      worlds/<level-name>/ (snapshot-manifest.txt is the commit \
      point; every save keeps a .bak previous generation). \
      Generation is deterministic from level-seed, so terrain \
      itself needs no storage; block edits, containers, entities \
      and structure records are what snapshots persist.\n"),
    ("config",
     "# config/\n\nExtra configuration files. The main settings live \
      in ../server.properties; whitelist.txt, ops.txt and \
      banned-players.txt (one name per line) live in the data \
      directory root next to it.\n"),
    ("logs",
     "# logs/\n\nServer logs. logs/latest.log receives every log line \
      when log-to-file=true in server.properties.\n"),
    ("players",
     "# players/\n\nPer-player data files \
      (<name>-<uuid8>.txt: position, gamemode, vitals, XP, \
      inventory, spawnpoint) written atomically with a .bak \
      backup when a player leaves and on autosave/shutdown, \
      loaded on join, if player-data-saving=true.\n"),
    ("crash-reports",
     "# crash-reports/\n\ncrash-<timestamp>.txt reports written when \
      the server panics, if crash-reports-enabled=true. Attach one \
      to a bug report.\n"),
];

#[derive(Clone, Debug, Default)]
pub struct LayoutReport {
    pub created_folders: Vec<String>,
    pub created_readmes: Vec<String>,
    pub properties_created: bool,
    /// (folder, entry count) for the four pack/plugin folders.
    pub scanned: Vec<(String, usize)>,
}

/// Create the folder layout + default server.properties under
/// `config.data_dir`, then scan the pack/plugin folders (respecting
/// their toggles). Existing files are never overwritten.
pub fn ensure_layout(config: &Config) -> std::io::Result<LayoutReport> {
    let mut report = LayoutReport::default();
    std::fs::create_dir_all(&config.data_dir)?;
    // Leftover temp files from a crashed atomic write (>1h old so
    // a concurrently running instance is never disturbed).
    persistence::cleanup_stale_tmp(&config.data_dir, 3600);
    persistence::cleanup_stale_tmp(&config.world_dir(), 3600);
    for (folder, readme) in LAYOUT_FOLDERS {
        let dir = config.data_dir.join(folder);
        let existed = dir.exists();
        std::fs::create_dir_all(&dir)?;
        if !existed {
            report.created_folders.push(folder.to_string());
        }
        // create_new: never overwrite, even if another instance
        // created the file between our check and write.
        if write_if_missing(&dir.join("README.md"), readme)? {
            report.created_readmes.push(folder.to_string());
        }
    }
    // worlds/<level-name>/ for the autosave snapshot.
    std::fs::create_dir_all(config.world_dir())?;
    if write_if_missing(
        &config.properties_path(),
        &config.render_properties(),
    )? {
        report.properties_created = true;
    }
    for (folder, enabled) in [
        ("plugins", config.plugins_enabled),
        ("datapacks", config.datapacks_enabled),
        ("resource_packs", config.resource_packs_enabled),
        ("behavior_packs", config.behavior_packs_enabled),
    ] {
        if !enabled {
            continue;
        }
        let count = std::fs::read_dir(config.data_dir.join(folder))
            .map(|entries| {
                entries.flatten()
                    .filter(|e| e.file_name() != "README.md")
                    .count()
            })
            .unwrap_or(0);
        report.scanned.push((folder.to_string(), count));
    }
    Ok(report)
}

/// Write `contents` only when `path` does not exist yet
/// (atomic create-new + fsync). Returns true when written.
fn write_if_missing(path: &Path, contents: &str) -> std::io::Result<bool> {
    use std::io::Write;
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(mut f) => {
            f.write_all(contents.as_bytes())?;
            f.sync_all()?;
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            Ok(false)
        }
        Err(e) => Err(e),
    }
}

/// Read a one-name-per-line list file (whitelist.txt / ops.txt /
/// banned-players.txt), reporting read errors. `#` starts a
/// comment; names are lowercased and de-duplicated. A missing file
/// is an empty list; an unreadable/invalid-UTF-8 file is an error
/// (the old code silently returned empty, which for whitelist.txt
/// could lock everyone out — or, read the other way, hide that the
/// operator's list never loaded).
pub fn read_name_list_checked(
    path: &Path,
) -> std::io::Result<Vec<String>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Vec::new())
        }
        Err(e) => return Err(e),
    };
    let mut out: Vec<String> = Vec::new();
    for name in text
        .lines()
        .map(|l| l.split('#').next().unwrap_or("").trim().to_lowercase())
        .filter(|l| !l.is_empty())
    {
        if !out.contains(&name) {
            out.push(name);
        }
    }
    Ok(out)
}

/// Back-compat wrapper: empty list on any error. Prefer
/// [`read_name_list_checked`] and log the error.
pub fn read_name_list(path: &Path) -> Vec<String> {
    read_name_list_checked(path).unwrap_or_default()
}

impl Config {
    /// Defaults + server.properties (if present) + env + CLI.
    /// `data_dir_hint` is the Android app-storage path from JNI.
    pub fn load(data_dir_hint: Option<PathBuf>) -> (Self, Vec<String>) {
        let mut c = Self::default();
        let args: Vec<String> = std::env::args().skip(1).collect();
        let (cli_dir, cli_port, mut errors) = parse_cli(&args);
        let env_dir = env_any(&["VELORS_DATA_DIR", "POCKETRUST_DATA_DIR"])
            .filter(|d| !d.trim().is_empty())
            .map(PathBuf::from);
        // CLI > env > Android hint > existing cwd install >
        // per-OS default. (The old order let VELORS_DATA_DIR
        // silently override an explicit --data-dir.)
        let (dir, source) = persistence::resolve_data_dir(
            cli_dir,
            env_dir,
            data_dir_hint,
            persistence::looks_like_install(Path::new(".")),
            persistence::platform_data_dir(std::env::consts::OS, |k| {
                std::env::var(k).ok()
            }),
        );
        c.data_dir = dir;
        c.data_dir_source = source.describe().to_string();
        c.cli_port = cli_port;
        match std::fs::read_to_string(c.properties_path()) {
            Ok(text) => errors.extend(c.apply_properties_text(&text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                // first run: ensure_layout creates it
            }
            Err(e) => errors.push(format!(
                "cannot read {}: {} (using defaults)",
                c.properties_path().display(),
                e
            )),
        }
        errors.extend(c.apply_env());
        if let Some(port) = cli_port {
            c.port = port;
        }
        c.clamp();
        (c, errors)
    }

    /// Back-compat entry point used by main.rs.
    pub fn from_env_args() -> Self {
        Self::load(None).0
    }

    fn apply_env(&mut self) -> Vec<String> {
        // VELORS_* is canonical; POCKETRUST_* is the pre-rebrand fallback.
        let mut errors = Vec::new();
        for (env, key) in [
            ("PORT", "server-port"), ("SEED", "level-seed"),
            ("THREADS", "worker-threads"), ("NAME", "server-name"),
            ("MOTD", "motd"), ("MAX_PLAYERS", "max-players"),
            ("VIEW_DISTANCE", "view-distance"),
        ] {
            let names = [format!("VELORS_{}", env),
                         format!("POCKETRUST_{}", env)];
            if let Some(v) = env_any(&[&names[0], &names[1]]) {
                if !v.trim().is_empty() {
                    if let Err(e) = self.apply(key, &v) {
                        errors.push(format!("env {}: {}", names[0], e));
                    }
                }
            }
        }
        errors
    }

    /// Re-read server.properties into a fresh config (for /reload).
    /// Returns (new config, errors, keys whose value changed).
    pub fn reload(&self) -> (Self, Vec<String>, Vec<String>) {
        let mut fresh = Self::default();
        fresh.data_dir = self.data_dir.clone();
        fresh.data_dir_source = self.data_dir_source.clone();
        fresh.cli_port = self.cli_port;
        let mut errors = Vec::new();
        match std::fs::read_to_string(self.properties_path()) {
            Ok(text) => errors = fresh.apply_properties_text(&text),
            Err(e) => errors.push(format!(
                "cannot read {}: {}", self.properties_path().display(), e)),
        }
        errors.extend(fresh.apply_env());
        // An empty/absent level-seed parses to a fresh random roll;
        // the running world keeps its resolved seed until restart
        // (the old code silently swapped in the new roll, so e.g.
        // the snapshot/StartGame seed diverged from the terrain).
        if !fresh.seed_specified {
            fresh.world_seed = self.world_seed;
            fresh.seed_specified = self.seed_specified;
            fresh.seed_source = self.seed_source.clone();
        }
        if let Some(port) = self.cli_port {
            fresh.port = port;
        }
        fresh.clamp();
        let changed = PROPERTIES.iter()
            .map(|(_, k, _)| *k)
            .filter(|k| self.value_of(k) != fresh.value_of(k))
            .map(|k| k.to_string())
            .collect();
        (fresh, errors, changed)
    }

    /// Resolve the effective world seed and persist it in the
    /// world folder. Manual level-seed wins and is written to
    /// worlds/<level-name>/seed.txt; empty level-seed (parsed as
    /// a random i64) reuses the persisted seed when the world
    /// already has one, otherwise that random roll is persisted
    /// for the new world. A missing level-seed line behaves like
    /// empty. Returns a human-readable source description.
    pub fn resolve_world_seed(&mut self) -> std::io::Result<String> {
        let dir = self.world_dir();
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("seed.txt");
        let existing = match std::fs::read_to_string(&path) {
            Ok(text) => Some(text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            // Unreadable is not "absent": never overwrite a seed we
            // could not read (that would silently change the world).
            Err(e) => return Err(e),
        };
        let persisted = existing
            .as_deref()
            .and_then(|t| t.trim().parse::<i64>().ok());
        if !self.seed_specified {
            if let Some(seed) = persisted {
                self.world_seed = seed;
                self.seed_source = "persisted".into();
                return Ok(format!("seed {} (persisted in {})",
                                  seed, path.display()));
            }
        }
        // Chosen seed: manual value, or the random roll from parse
        // time (fresh roll when level-seed was absent entirely).
        if !self.seed_specified && self.seed_source != "random" {
            self.world_seed = Self::random_seed_i64();
        }
        if !self.seed_specified {
            self.seed_source = "random".into();
        } else {
            self.seed_source = "manual".into();
        }
        let mut note = String::new();
        if existing.is_some() {
            if persisted.is_none() {
                // Corrupt seed.txt: quarantine, never silently
                // destroy the only record of the world's seed.
                let kept = persistence::quarantine(&path)?;
                note = format!(
                    "; corrupt seed.txt quarantined to {}",
                    kept.display()
                );
            }
        }
        // Atomic write, skipped when the file already says this
        // (manual seed used to be rewritten on every start).
        if existing.as_deref().map(|t| t.trim())
            != Some(self.world_seed.to_string().as_str())
        {
            persistence::atomic_write_str(
                &path,
                &format!("{}\n", self.world_seed),
                self.atomic_options(),
            )?;
        }
        Ok(format!("seed {} ({}, persisted in {}){}",
                   self.world_seed, self.seed_source, path.display(),
                   note))
    }

    /// Random i64 world seed (empty level-seed, vanilla-style):
    /// wall-clock nanos + pid + a per-process counter through a
    /// splitmix64 finalizer, so back-to-back parses in one
    /// process still roll different seeds.
    fn random_seed_i64() -> i64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let mut x = nanos
            ^ ((std::process::id() as u64) << 32)
            ^ n.wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ 0xD1B5_4A32_D192_ED03;
        // splitmix64 finalizer for a well-mixed i64 seed.
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^= x >> 31;
        x as i64
    }

    pub fn worker_threads(&self) -> usize {
        if self.threads > 0 { self.threads } else { auto_threads() }
    }
    pub fn network_thread_count(&self) -> usize {
        if self.network_threads > 0 {
            self.network_threads
        } else {
            self.worker_threads().clamp(2, 8)
        }
    }
    pub fn chunk_thread_count(&self) -> usize {
        if self.chunk_generation_threads > 0 {
            self.chunk_generation_threads
        } else {
            self.worker_threads()
        }
    }
    pub fn entity_thread_count(&self) -> usize {
        if self.entity_threads > 0 {
            self.entity_threads
        } else {
            self.worker_threads()
        }
    }
}

/// Parse CLI args (without argv[0]): `--data-dir <path>` /
/// `--data-dir=<path>`, `--port <n>` / `--port=<n>`, and the legacy
/// bare numeric port (`velors 19133`). A bare number that is a
/// flag's value is never mistaken for the port, and malformed
/// known flags are errors instead of being silently ignored.
pub fn parse_cli(
    args: &[String],
) -> (Option<PathBuf>, Option<u16>, Vec<String>) {
    let mut data_dir = None;
    let mut port = None;
    let mut errors = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if arg == "--data-dir" || arg == "--port" {
            match args.get(i + 1) {
                Some(v) => {
                    if arg == "--data-dir" {
                        data_dir = Some(PathBuf::from(v));
                    } else {
                        match v.parse::<u16>() {
                            Ok(p) => port = Some(p),
                            Err(_) => errors.push(format!(
                                "--port: '{}' is not a valid port", v)),
                        }
                    }
                    i += 1;
                }
                None => errors.push(format!("{} needs a value", arg)),
            }
        } else if let Some(v) = arg.strip_prefix("--data-dir=") {
            if v.is_empty() {
                errors.push("--data-dir= needs a value".to_string());
            } else {
                data_dir = Some(PathBuf::from(v));
            }
        } else if let Some(v) = arg.strip_prefix("--port=") {
            match v.parse::<u16>() {
                Ok(p) => port = Some(p),
                Err(_) => errors.push(format!(
                    "--port: '{}' is not a valid port", v)),
            }
        } else if port.is_none() {
            if let Ok(p) = arg.parse::<u16>() {
                port = Some(p);
            }
        }
        i += 1;
    }
    (data_dir, port, errors)
}

fn auto_threads() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4)
}
fn env_any(names: &[&str]) -> Option<String> {
    names.iter().find_map(|n| std::env::var(n).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn properties_roundtrip() {
        let c = Config::default();
        let text = c.render_properties();
        let mut back = Config::default();
        // Perturb first so the roundtrip actually proves parsing.
        back.apply("motd", "changed").unwrap();
        back.apply("generation-enabled", "false").unwrap();
        let errors = back.apply_properties_text(&text);
        assert!(errors.is_empty(), "{:?}", errors);
        for (_, key, _) in PROPERTIES {
            assert_eq!(c.value_of(key), back.value_of(key), "{}", key);
        }
        assert!(PROPERTIES.len() >= 90, "only {} properties",
                PROPERTIES.len());
    }

    #[test]
    fn apply_aliases_and_errors() {
        let mut c = Config::default();
        c.apply("modules.caves", "off").unwrap();
        assert!(!c.caves_enabled);
        c.apply("gamemode", "creative").unwrap();
        assert_eq!(c.gamemode, 1);
        c.apply("level-type", "flat").unwrap();
        assert!(c.gen_options().is_flat_or_void());
        assert!(c.apply("no-such-key", "1").is_err());
        assert!(c.apply("view-distance", "banana").is_err());
        c.apply("view-distance", "999").unwrap();
        assert_eq!(c.view_distance, 32); // clamped
    }

    #[test]
    fn seed_empty_random_persisted_manual_pinned() {
        let dir = std::env::temp_dir()
            .join(format!("velors-seed-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // Empty level-seed: random, persisted, reused next start.
        let mut c = Config::default();
        c.data_dir = dir.clone();
        c.apply("level-seed", "").unwrap();
        assert!(!c.seed_specified);
        assert_eq!(c.seed_source, "random");
        assert_eq!(c.value_of("level-seed").unwrap(), "");
        // Empty parses to a random i64 immediately; a second
        // empty parse rolls a different one.
        let provisional = c.world_seed;
        let mut c_roll = Config::default();
        c_roll.apply("level-seed", "").unwrap();
        assert_ne!(c_roll.world_seed, provisional);
        let msg = c.resolve_world_seed().unwrap();
        assert!(msg.contains("random"), "{msg}");
        // The parse-time roll is what gets persisted.
        let rolled = c.world_seed;
        assert_eq!(rolled, provisional);
        assert!(dir.join("worlds/world/seed.txt").exists());
        let mut c2 = Config::default();
        c2.data_dir = dir.clone();
        let msg2 = c2.resolve_world_seed().unwrap();
        assert!(msg2.contains("persisted"), "{msg2}");
        assert_eq!(c2.world_seed, rolled);
        // Manual numeric seed pins and overwrites the persisted one.
        let mut c3 = Config::default();
        c3.data_dir = dir.clone();
        c3.apply("level-seed", "20261214").unwrap();
        assert!(c3.seed_specified);
        c3.resolve_world_seed().unwrap();
        assert_eq!(c3.world_seed, 20261214);
        assert_eq!(std::fs::read_to_string(
            dir.join("worlds/world/seed.txt")).unwrap().trim(),
            "20261214");
        // Text seed: Java hashCode like vanilla ("abc" -> 96354).
        let mut c4 = Config::default();
        c4.apply("level-seed", "abc").unwrap();
        assert_eq!(c4.world_seed, 96354);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn layout_creates_folders_and_properties() {
        let dir = std::env::temp_dir()
            .join(format!("velors-layout-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut c = Config::default();
        c.data_dir = dir.clone();
        let report = ensure_layout(&c).unwrap();
        assert_eq!(report.created_folders.len(), LAYOUT_FOLDERS.len());
        assert!(report.properties_created);
        for (folder, _) in LAYOUT_FOLDERS {
            assert!(dir.join(folder).join("README.md").exists(),
                    "{}", folder);
        }
        assert!(dir.join("worlds/world").is_dir());
        // Second run creates nothing and does not overwrite edits.
        std::fs::write(dir.join("server.properties"),
                       "motd=edited\n").unwrap();
        let report2 = ensure_layout(&c).unwrap();
        assert!(report2.created_folders.is_empty());
        assert!(!report2.properties_created);
        assert_eq!(std::fs::read_to_string(
            dir.join("server.properties")).unwrap(), "motd=edited\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn level_name_cannot_escape_worlds() {
        let mut c = Config::default();
        c.apply("level-name", "..").unwrap();
        assert_eq!(c.level_name, "world");
        c.apply("level-name", "../../etc").unwrap();
        assert!(!c.level_name.contains('/'));
        assert_ne!(c.level_name, "..");
        c.apply("level-name", "CON").unwrap();
        assert_eq!(c.level_name, "_CON");
        c.apply("level-name", "دنیای من").unwrap();
        assert_eq!(c.level_name, "دنیای من");
    }

    #[test]
    fn nan_and_absurd_values_clamped() {
        let mut c = Config::default();
        c.apply("tick-rate", "NaN").unwrap();
        assert_eq!(c.tick_rate, 20.0);
        c.apply("mob-cap-multiplier", "inf").unwrap();
        assert_eq!(c.mob_cap_multiplier, 1.0);
        c.apply("worker-threads", "99999").unwrap();
        assert_eq!(c.threads, 256);
        c.apply("initial-time-of-day", "-100").unwrap();
        assert_eq!(c.initial_time_of_day, 23900);
        c.apply("session-timeout-seconds", "0").unwrap();
        assert_eq!(c.session_timeout_seconds, 1);
    }

    #[test]
    fn parse_cli_forms() {
        let args: Vec<String> = ["--data-dir", "123", "19133"]
            .iter().map(|s| s.to_string()).collect();
        let (dir, port, errors) = parse_cli(&args);
        assert_eq!(dir, Some(PathBuf::from("123")));
        assert_eq!(port, Some(19133));
        assert!(errors.is_empty());
        let args: Vec<String> = ["--data-dir=/srv/velors", "--port=19134"]
            .iter().map(|s| s.to_string()).collect();
        let (dir, port, errors) = parse_cli(&args);
        assert_eq!(dir, Some(PathBuf::from("/srv/velors")));
        assert_eq!(port, Some(19134));
        assert!(errors.is_empty());
        let args: Vec<String> = ["--data-dir"]
            .iter().map(|s| s.to_string()).collect();
        assert_eq!(parse_cli(&args).2.len(), 1);
        let args: Vec<String> = ["--port", "banana"]
            .iter().map(|s| s.to_string()).collect();
        assert_eq!(parse_cli(&args).2.len(), 1);
    }

    #[test]
    fn reload_preserves_seed_and_cli_port() {
        let dir = std::env::temp_dir()
            .join(format!("velors-reload-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("server.properties"),
                       "level-seed=\nserver-port=19132\nmotd=x\n")
            .unwrap();
        let mut c = Config::default();
        c.data_dir = dir.clone();
        c.world_seed = 424242;
        c.seed_source = "persisted".into();
        c.cli_port = Some(19199);
        c.port = 19199;
        let (fresh, errors, _changed) = c.reload();
        assert!(errors.is_empty(), "{:?}", errors);
        assert_eq!(fresh.world_seed, 424242);
        assert_eq!(fresh.port, 19199);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_seed_quarantined_not_destroyed() {
        let dir = std::env::temp_dir()
            .join(format!("velors-seed-corrupt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let world = dir.join("worlds").join("world");
        std::fs::create_dir_all(&world).unwrap();
        std::fs::write(world.join("seed.txt"), "not-a-seed\n").unwrap();
        let mut c = Config::default();
        c.data_dir = dir.clone();
        let msg = c.resolve_world_seed().unwrap();
        assert!(msg.contains("quarantined"), "{msg}");
        let kept: Vec<_> = std::fs::read_dir(&world).unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy()
                .contains("corrupt"))
            .collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(
            std::fs::read_to_string(kept[0].path()).unwrap(),
            "not-a-seed\n");
        // New seed.txt parses and is reused.
        let mut c2 = Config::default();
        c2.data_dir = dir.clone();
        c2.resolve_world_seed().unwrap();
        assert_eq!(c2.world_seed, c.world_seed);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn name_list_checked_dedupes_and_errors() {
        let dir = std::env::temp_dir()
            .join(format!("velors-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(read_name_list_checked(&dir.join("missing.txt"))
            .unwrap().is_empty());
        std::fs::write(dir.join("ops.txt"), "Zuri\n# comment\nzuri\nEXBY # x\n")
            .unwrap();
        assert_eq!(read_name_list_checked(&dir.join("ops.txt")).unwrap(),
                   vec!["zuri".to_string(), "exby".to_string()]);
        std::fs::write(dir.join("bad.txt"), [0xff, 0xfe]).unwrap();
        assert!(read_name_list_checked(&dir.join("bad.txt")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
