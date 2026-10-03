//! Command-line interface. CLI flags are the highest-precedence config layer.

use std::path::PathBuf;

use clap::Parser;

/// Velors — Minecraft Bedrock Edition server software written in Rust.
#[derive(Debug, Parser)]
#[command(name = "velors", version, about)]
pub struct Cli {
    /// Path to the main config file.
    #[arg(long, default_value = "velors.toml", value_name = "FILE")]
    pub config: PathBuf,

    /// Override a config key (repeatable), e.g. --set server.port=19133.
    #[arg(long = "set", value_name = "KEY=VALUE")]
    pub sets: Vec<String>,

    /// Validate the configuration and exit (non-zero on any problem).
    #[arg(long)]
    pub check_config: bool,

    /// Print the merged configuration with the source of each value, then exit.
    #[arg(long)]
    pub print_config: bool,

    /// Write a fresh commented default config file, then exit.
    #[arg(long)]
    pub generate_config: bool,
}
