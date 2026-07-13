# VeloRS Documentation

Welcome to the VeloRS documentation. This is the extended reference for server operators and plugin developers — for a project overview, see the [root README](../README.md).

## Start Here

| If you want to... | Read |
|---|---|
| Install and run your first server | [getting-started.md](getting-started.md) |
| Understand every configuration option | [configuration.md](configuration.md) |
| Write or port a plugin | [plugin-api.md](plugin-api.md) |
| Understand performance characteristics and benchmarking | [performance.md](performance.md) |
| Understand internal architecture (for contributors) | [../ARCHITECTURE.md](../ARCHITECTURE.md) |

## Documentation Map

```
docs/
├── index.md              # you are here
├── getting-started.md    # installation, first launch, importing worlds
├── configuration.md      # full server.toml / permissions.toml reference
├── plugin-api.md         # native plugin API + PocketMine compatibility layer
└── performance.md        # tuning guidance and benchmark methodology
```

## Versioning Note

This documentation tracks the `main` branch. If you're running a tagged release, check the corresponding tag/branch in the repository for documentation matching that version — the plugin API in particular can change between minor pre-1.0 releases (see [ROADMAP.md](../ROADMAP.md)).

## Getting Help

If something in these docs is unclear or incorrect, please open an issue — documentation issues are just as welcome as code issues. See [SUPPORT.md](../SUPPORT.md) for the full list of support channels.
