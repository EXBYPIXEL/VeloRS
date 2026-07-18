//! Network bring-up: RakNet listeners (IPv4 + optional IPv6), MOTD refresh,
//! the accept loop, and the per-connection login pipeline. Each accepted
//! connection drives a [`Session`] through the Bedrock login sequence; Phase 3
//! continues from a completed login with StartGame and world streaming.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use velors_config::{GameMode, VelorsConfig};
use velors_player::{Session, SessionOutcome};
use velors_raknet::io::{RakConnection, RakListener};
use velors_raknet::motd::Motd;
use velors_raknet::types::{RakPriority, RakReliability};
use velors_world::World;

/// Player-count source for the MOTD; the session layer updates it from Phase 2.
pub type OnlineCounter = Arc<AtomicU32>;

/// The shared world, locked per packet batch. Sessions and the autosave task
/// contend on it; the Phase 6 tick loop takes ownership of scheduling.
pub type SharedWorld = Arc<tokio::sync::Mutex<World>>;

fn motd_for(config: &VelorsConfig, guid: u64, online: u32) -> Motd {
    let gamemode = match config.world.default_gamemode {
        GameMode::Survival => "Survival",
        GameMode::Creative => "Creative",
        GameMode::Adventure => "Adventure",
        GameMode::Spectator => "Spectator",
    };
    Motd {
        motd: config.server.motd.clone(),
        sub_motd: config.server.sub_motd.clone(),
        online_players: online,
        max_players: config.server.max_players,
        guid,
        gamemode: gamemode.into(),
        port_v4: config.server.port,
        port_v6: config.server.port_v6,
    }
}

async fn bind(config: &VelorsConfig, addr: SocketAddr, guid: u64) -> anyhow::Result<RakListener> {
    let server = &config.server;
    let network = &config.network;
    let listener = RakListener::bind(addr, |c| {
        c.guid = guid;
        c.max_connections = server.max_players as usize;
        c.max_sessions_per_ip = network.max_sessions_per_ip as usize;
        c.max_mtu_size = network.mtu;
        c.session_timeout = Duration::from_secs(network.timeout_secs);
        c.message = motd_for(config, guid, 0)
            .render()
            .into_bytes()
            .into_boxed_slice();
    })
    .await?;
    Ok(listener)
}

/// Starts the RakNet listeners and their accept/MOTD tasks.
///
/// Returns the shared online-player counter (MOTD refresh reads it).
pub async fn start(config: &VelorsConfig, world: SharedWorld) -> anyhow::Result<OnlineCounter> {
    let online: OnlineCounter = Arc::new(AtomicU32::new(0));
    let guid: u64 = rand_guid();

    let v4_addr: SocketAddr = format!("{}:{}", config.server.address, config.server.port)
        .parse()
        .map_err(|e| anyhow::anyhow!("invalid [server] address/port: {e}"))?;

    let mut listeners = vec![bind(config, v4_addr, guid).await?];
    tracing::info!("listening on {v4_addr} (RakNet)");

    if config.server.port_v6 != 0 {
        let v6_addr: SocketAddr = format!("[::]:{}", config.server.port_v6).parse()?;
        match bind(config, v6_addr, guid).await {
            Ok(listener) => {
                tracing::info!("listening on {v6_addr} (RakNet, IPv6)");
                listeners.push(listener);
            }
            // Dual-stack is best-effort: hosts without IPv6 still serve IPv4.
            Err(e) => tracing::warn!(
                "IPv6 listener on port {} failed: {e}",
                config.server.port_v6
            ),
        }
    }

    let refresh = Duration::from_millis(
        1000 * u64::from(config.network.motd_refresh_ticks)
            / u64::from(config.server.tick_rate).max(1),
    )
    .max(Duration::from_millis(250));

    for mut listener in listeners {
        let config = config.clone();
        let online = Arc::clone(&online);
        let world = Arc::clone(&world);

        tokio::spawn(async move {
            let mut motd_timer = tokio::time::interval(refresh);
            loop {
                tokio::select! {
                    accepted = listener.accept() => {
                        let Ok(connection) = accepted else { break };
                        tracing::info!("RakNet session established from {}", connection.addr());
                        tokio::spawn(run_session(connection, config.clone(), Arc::clone(&world)));
                    }
                    _ = motd_timer.tick() => {
                        let current = online.load(Ordering::Relaxed);
                        listener.set_message(
                            motd_for(&config, guid, current).render().into_bytes(),
                        );
                    }
                }
            }
        });
    }

    Ok(online)
}

/// Drives one RakNet connection through the Bedrock login sequence. Game
/// payloads flow to a [`Session`]; its outbound payloads and terminal outcome
/// are relayed back over reliable-ordered RakNet. Phase 3 continues from the
/// `Complete` outcome with StartGame and chunk streaming.
async fn run_session(mut connection: RakConnection, config: VelorsConfig, world: SharedWorld) {
    let addr = connection.addr();
    let from_trusted_proxy = is_trusted_proxy(&config, addr);
    let now = unix_now();
    let mut session = if from_trusted_proxy {
        Session::new_proxied(&config, now)
    } else {
        Session::new(&config, now)
    };

    while let Ok(payload) = connection.recv().await {
        let outcome = {
            let mut world = world.lock().await;
            session.handle_payload(&payload, &mut world)
        };
        while let Some(reply) = session.poll_send() {
            if connection
                .send(reply, RakReliability::ReliableOrdered, RakPriority::Normal)
                .await
                .is_err()
            {
                return;
            }
        }
        match outcome {
            SessionOutcome::Continue => {}
            SessionOutcome::Complete(identity) => {
                // The session has already queued StartGame + spawn chunks; the
                // loop keeps relaying so the client spawns into the world.
                tracing::info!(
                    "{addr}: login complete for {} (xuid {}, xbox-auth {})",
                    identity.display_name,
                    if config.logging.log_ips {
                        identity.xuid.as_str()
                    } else {
                        "***"
                    },
                    identity.xbox_authenticated,
                );
            }
            SessionOutcome::Disconnect(reason) => {
                tracing::info!("{addr}: login rejected: {reason}");
                let _ = connection.close().await;
                return;
            }
        }
    }
    tracing::info!("RakNet session from {addr} closed");
}

/// Whether identity forwarding from `addr` should be trusted (proxy allowlist).
fn is_trusted_proxy(config: &VelorsConfig, addr: SocketAddr) -> bool {
    config.network.proxy.enabled
        && config
            .network
            .proxy
            .trusted_proxies
            .iter()
            .any(|trusted| trusted.parse::<IpAddr>().is_ok_and(|ip| ip == addr.ip()))
}

fn unix_now() -> i64 {
    std::time::UNIX_EPOCH
        .elapsed()
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(0))
        .unwrap_or(0)
}

fn rand_guid() -> u64 {
    // No strong randomness needed: the GUID only distinguishes servers in pongs.
    std::time::UNIX_EPOCH
        .elapsed()
        .map_or(0x5645_4C4F_5253_0001, |d| {
            u64::try_from(d.as_nanos() & u128::from(u64::MAX)).unwrap_or(0) ^ 0x5645_4C4F_5253_0001
        })
}
