# Configuration Reference

VeloRS configuration is layered: built-in defaults → `server.toml` → environment variables. Every key is validated against a schema at startup; an unknown key or a value of the wrong type fails startup with a specific error rather than being silently ignored.

## `server.toml`

### `[server]`

| Key | Type | Default | Description |
|---|---|---|---|
| `motd` | string | `"A VeloRS Server"` | Message shown in the server list |
| `max-players` | integer | `20` | Maximum concurrent connections |
| `tick-rate` | integer | `20` | Simulation ticks per second |
| `online-mode` | boolean | `true` | Whether to verify player identity via Xbox Live authentication |
| `whitelist` | boolean | `false` | Restrict joins to players listed in `whitelist.toml` |

### `[network]`

| Key | Type | Default | Description |
|---|---|---|---|
| `bind-address` | string | `"0.0.0.0:19132"` | UDP address the RakNet listener binds to |
| `compression-threshold` | integer | `256` | Minimum packet size (bytes) before compression is applied |
| `max-connections` | integer | `128` | Upper bound on concurrent in-progress connections, including unauthenticated handshakes |

### `[world]`

| Key | Type | Default | Description |
|---|---|---|---|
| `name` | string | `"world"` | World directory under `worlds/` |
| `generator` | string | `"vanilla"` | World generator: `vanilla`, `flat`, or `void` |
| `seed` | integer or string | random | World generation seed |
| `view-distance` | integer | `10` | Chunk radius sent to clients |
| `simulation-distance` | integer | `8` | Chunk radius that receives full entity/tick simulation |

### `[performance]`

| Key | Type | Default | Description |
|---|---|---|---|
| `worker-threads` | integer | number of logical cores | Size of the ECS scheduler's worker pool |
| `chunk-io-threads` | integer | `2` | Threads dedicated to chunk (de)serialization and generation |
| `entity-ai-tick-budget` | integer | `64` | Max A\* pathfinding nodes evaluated per entity per tick |

## `permissions.toml`

Defines role-based permission groups and per-command overrides.

```toml
[groups.default]
permissions = ["velors.command.help", "velors.command.spawn"]

[groups.operator]
inherits = ["default"]
permissions = ["*"]

[players]
"Notch" = "operator"
```

Wildcards (`*`) grant all permissions within the scope they're declared. Permission nodes follow the `namespace.category.action` convention (e.g. `velors.command.gamemode`, `myplugin.economy.pay`).

## Per-World Overrides

`worlds/<name>/world.toml` overrides generation and gameplay settings for a specific world without affecting others:

```toml
[generation]
generator = "flat"
layers = ["bedrock", "dirt:3", "grass"]

[gamerules]
do-daylight-cycle = true
mob-griefing = false
keep-inventory = false
```

## Plugin Configuration

Each plugin owns its configuration file at `plugins/<plugin-name>/config.toml`, validated independently against that plugin's own schema (see [plugin-api.md](plugin-api.md#configuration)). Core server configuration and plugin configuration are never merged into the same file — this keeps a plugin update from being able to silently alter core server behavior.

## Environment Variable Overrides

Any `server.toml` key can be overridden via environment variable, useful for container deployments:

```bash
VELORS_SERVER__MAX_PLAYERS=50
VELORS_NETWORK__BIND_ADDRESS=0.0.0.0:19133
```

The mapping is `VELORS_<SECTION>__<KEY>` (double underscore separates section from key), uppercased, with hyphens converted to underscores. Environment overrides take precedence over `server.toml` but are logged at startup so the effective configuration is never a silent surprise.

## Validating Configuration Without Starting the Server

```bash
velors-server --check-config
```

This loads and validates the full configuration layering and exits with a non-zero status and a specific error message if anything fails validation — useful in CI or deployment scripts before restarting a live server.
