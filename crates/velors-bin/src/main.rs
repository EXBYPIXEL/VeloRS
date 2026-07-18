//! Velors server entry point: CLI parsing, config load, logging, subsystem
//! wiring, and graceful shutdown. Startup flow modeled on PocketMine-MP's
//! bootstrap (generate config on first run, refuse to start on invalid config).

mod cli;
mod console;
mod network;
mod world;

use std::sync::Arc;

use clap::Parser as _;
use velors_config::{LoadOptions, LoadedConfig};
use velors_protocol::version::{GAME_VERSION, PROTOCOL_VERSION, SERVER_SOFTWARE};

fn main() {
    let cli = cli::Cli::parse();
    match run(&cli) {
        Ok(code) => std::process::exit(code),
        Err(err) => {
            // Config errors are user errors: print them cleanly, no backtrace noise.
            eprintln!("error: {err:#}");
            std::process::exit(1);
        }
    }
}

fn run(cli: &cli::Cli) -> anyhow::Result<i32> {
    if cli.generate_config {
        return generate_config(cli);
    }

    let opts = LoadOptions {
        config_path: cli.config.clone(),
        // Tooling modes only inspect; a normal start creates the file like BDS does.
        write_default_if_missing: !(cli.check_config || cli.print_config),
        env: None,
        cli_sets: cli.sets.clone(),
    };

    if cli.check_config && !cli.config.exists() {
        anyhow::bail!("config file {} does not exist", cli.config.display());
    }

    let loaded = velors_config::load(&opts)?;

    if cli.print_config {
        print!("{}", velors_config::print_with_sources(&loaded));
        return Ok(0);
    }
    if cli.check_config {
        println!("{} is valid", cli.config.display());
        return Ok(0);
    }

    serve(&loaded)
}

fn generate_config(cli: &cli::Cli) -> anyhow::Result<i32> {
    anyhow::ensure!(
        !cli.config.exists(),
        "{} already exists; delete it first to regenerate",
        cli.config.display()
    );
    std::fs::write(&cli.config, velors_config::render_default_file())?;
    println!("wrote {}", cli.config.display());
    Ok(0)
}

/// Brings the server up, waits for a shutdown signal, and tears down cleanly.
fn serve(loaded: &LoadedConfig) -> anyhow::Result<i32> {
    let config = &loaded.config;
    let _log_guard = velors_telemetry::init(&config.logging)?;

    print_banner();
    tracing::info!(
        "{SERVER_SOFTWARE} {} — Minecraft Bedrock {GAME_VERSION} (protocol {PROTOCOL_VERSION})",
        env!("CARGO_PKG_VERSION"),
    );

    if loaded.generated_default_file {
        tracing::info!("generated default config at velors.toml — review it and restart to tune");
    }
    if let Some(migration) = &loaded.migration {
        tracing::warn!(
            "config migrated from version {} to {} (backup: {})",
            migration.from_version,
            migration.to_version,
            migration.backup_path.display()
        );
        for change in &migration.changes {
            tracing::warn!("  config migration: {change}");
        }
    }

    tracing::info!(
        "preset \"{}\" · {}:{} · max {} players · view distance {}",
        config.preset,
        config.server.address,
        config.server.port,
        config.server.max_players,
        config.server.view_distance,
    );

    // I/O runtime; CPU-bound pools (rayon) arrive with worldgen/lighting.
    let mut runtime = tokio::runtime::Builder::new_multi_thread();
    runtime.enable_all();
    if config.performance.async_io_threads > 0 {
        runtime.worker_threads(config.performance.async_io_threads as usize);
    }
    let runtime = runtime.build()?;

    let shared_world = world::open(config)?;

    runtime.block_on(async {
        let _online = network::start(config, Arc::clone(&shared_world)).await?;
        world::spawn_autosave(config, Arc::clone(&shared_world));

        // The console reads commands from stdin; `stop` triggers this notify,
        // as does a ctrl-c/SIGTERM, whichever comes first.
        let shutdown = Arc::new(tokio::sync::Notify::new());
        console::spawn(Arc::clone(&shared_world), Arc::clone(&shutdown));
        tracing::info!("console ready — type 'help' or 'stop'");

        // Further subsystems attach here phase by phase (tick loop, entities, ...).
        tokio::select! {
            () = wait_for_shutdown_signal() => {}
            () = shutdown.notified() => {}
        }

        if config.world.autosave.on_shutdown {
            match shared_world.lock().await.save() {
                Ok(chunks) => tracing::info!("world saved on shutdown ({chunks} chunks written)"),
                Err(e) => tracing::error!("world save on shutdown failed: {e}"),
            }
        }
        Ok::<(), anyhow::Error>(())
    })?;

    tracing::info!("shutting down: {}", config.server.shutdown_message);
    Ok(0)
}

async fn wait_for_shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut sigterm = match signal(SignalKind::terminate()) {
            Ok(s) => s,
            Err(e) => {
                tracing::error!("cannot install SIGTERM handler: {e}");
                let _ = tokio::signal::ctrl_c().await;
                return;
            }
        };
        tokio::select! {
            _ = tokio::signal::ctrl_c() => tracing::info!("received ctrl-c"),
            _ = sigterm.recv() => tracing::info!("received SIGTERM"),
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
        tracing::info!("received ctrl-c");
    }
}

fn print_banner() {
    println!(
        r"
 __     __   _       ____  ____
 \ \   / /__| | ___ |  _ \/ ___|
  \ \ / / _ \ |/ _ \| |_) \___ \
   \ V /  __/ | (_) |  _ < ___) |
    \_/ \___|_|\___/|_| \_\____/
"
    );
}
