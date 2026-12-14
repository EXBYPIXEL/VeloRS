//! velors server configuration — env/CLI overridable.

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

#[derive(Clone, Debug)]
pub struct Config {
    pub server_name: String,
    pub motd: String,
    pub max_players: u32,
    pub port: u16,
    pub max_mtu: u16,
    pub view_distance: i32,
    pub gamemode: i32,
    pub op_all_players: bool,
    pub world_seed: i64,
    pub world_type: String,
    pub threads: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            server_name: "velors".into(),
            motd: "velors Server".into(),
            max_players: 20,
            port: 19132,
            max_mtu: 1492,
            view_distance: 6,
            gamemode: 0,
            op_all_players: true,
            world_seed: WORLD_SEED,
            world_type: "vanilla".into(),
            threads: 0, // 0 = all cores
        }
    }
}

impl Config {
    pub fn from_env_args() -> Self {
        let mut c = Self::default();
        // VELORS_* is canonical; POCKETRUST_* kept as a legacy fallback
        // from before the rebrand so existing launch scripts keep working.
        fn env_any(names: &[&str]) -> Option<String> {
            names.iter().find_map(|n| std::env::var(n).ok())
        }
        if let Some(p) = env_any(&["VELORS_PORT", "POCKETRUST_PORT"]) {
            if let Ok(p) = p.parse() { c.port = p; }
        }
        if let Some(s) = env_any(&["VELORS_SEED", "POCKETRUST_SEED"]) {
            if let Ok(s) = s.parse() { c.world_seed = s; }
        }
        if let Some(t) = env_any(&["VELORS_THREADS", "POCKETRUST_THREADS"]) {
            if let Ok(t) = t.parse() { c.threads = t; }
        }
        if let Some(n) = env_any(&["VELORS_NAME", "POCKETRUST_NAME"]) {
            if !n.trim().is_empty() { c.server_name = n; }
        }
        if let Some(m) = env_any(&["VELORS_MOTD", "POCKETRUST_MOTD"]) {
            if !m.trim().is_empty() { c.motd = m; }
        }
        let args: Vec<String> = std::env::args().collect();
        if let Some(p) = args.get(1).and_then(|a| a.parse().ok()) {
            c.port = p;
        }
        c
    }
    pub fn worker_threads(&self) -> usize {
        if self.threads > 0 { self.threads }
        else { std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4) }
    }
}
