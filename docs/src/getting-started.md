# Getting Started

## Requirements

| Requirement | Notes |
|---|---|
| OS | Linux (x86_64/aarch64), Windows 10+, macOS 12+ |
| Memory | 1 GB minimum for a small world; scales with view distance and player count |
| Rust toolchain | Only required if building from source (1.79+) |

## Installing

### Option 1 — Prebuilt binary

Download the latest release for your platform from the [Releases](https://github.com/EXBYPIXEL/VeloRS/releases) page, extract it, and you should have a `velors-server` (or `velors-server.exe`) executable plus a `default/` directory with starter configuration.

### Option 2 — Build from source

```bash
git clone https://github.com/EXBYPIXEL/VeloRS.git
cd velors
cargo build --release -p velors-server
```

The binary will be at `target/release/velors-server`.

## First Launch

From the directory where you want your server's data to live:

```bash
./velors-server
```

On first run, VeloRS generates a default `server.toml`, a `permissions.toml`, and an empty `worlds/` directory, then exits so you can review the defaults before starting the world for real. Run it again to start the server:

```bash
./velors-server
```

You should see log output indicating the network listener has bound and the default world has finished loading (or generating, if it's new).

## Minimal Configuration

At minimum, most operators will want to set:

```toml
# server.toml
[network]
bind-address = "0.0.0.0:19132"

[world]
name = "world"
view-distance = 10

[server]
motd = "A VeloRS Server"
max-players = 20
```

See [configuration.md](configuration.md) for the complete reference.

## Connecting a Client

Point a Bedrock client at your server's IP and port (default `19132`, UDP). If you're testing locally, `127.0.0.1:19132` works from the same machine; for LAN or internet play, make sure UDP/19132 is open on your firewall/router.

## Supported Protocol Versions

VeloRS maintains translation support for a range of recent Bedrock protocol versions concurrently. Check the table below (kept current with each release) before connecting with a client far outside the supported range:

| Bedrock Client Version Range | Support Status |
|---|---|
| Latest stable release | ✅ Fully supported |
| Previous 2–3 stable releases | ✅ Fully supported |
| Older releases | ⚠️ Best-effort — some newer entity/block behavior may not translate |
| Preview/beta client builds | ❌ Not supported until stabilized upstream |

## Importing an Existing World

VeloRS's world storage uses a LevelDB-backed layout compatible with Bedrock's on-disk chunk format.

1. Stop VeloRS if it's running.
2. Copy your existing world folder into `worlds/<name>/`.
3. Set `[world] name = "<name>"` in `server.toml`.
4. Start the server and check the log for any chunk-decode warnings — these indicate block or entity states VeloRS doesn't yet recognize (see [ROADMAP.md](../ROADMAP.md) for current world-generation and gameplay parity status).

Back up the original world folder before importing — while import is non-destructive by design, it's good practice with any world data.

## Next Steps

- [configuration.md](configuration.md) — full configuration reference
- [plugin-api.md](plugin-api.md) — installing and writing plugins
- [performance.md](performance.md) — tuning for your hardware and player count
