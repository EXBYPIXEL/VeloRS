# velors documentation — Minecraft Bedrock server in Rust

🌐 Website: [velors.ir](https://velors.ir) — future home of docs and
downloads; not live yet (the site goes live when velors is complete).

Documentation for velors, the multithreaded Minecraft Bedrock Edition server software written in Rust (Android, Windows, Linux). Start with the [README](../README.md) and the [latest release](https://github.com/EXBYPIXEL/VeloRS/releases/latest).

- [../PROVENANCE.md](../PROVENANCE.md) — per-file provenance audit:
  vendored crates vs adaptation shims vs adapted/rewritten vs velors
  core, and the wiring tiers (core/world/gameplay/items/command/
  client-lib/mod_api are root dependencies since the 2026-12-15
  wiring wave; most gameplay calls in entities/villager remain
  cfg-gated off in default builds)
- [../NOTICE.md](../NOTICE.md) — licence/attribution record
- [QA_JOIN.md](QA_JOIN.md) — join/spawn QA status, heavy-packet
  measurements
- [BROKEN_PACKET.md](BROKEN_PACKET.md) — broken-packet / black-screen
  capture diff
- [QA_BH_VS_VELORS.md](QA_BH_VS_VELORS.md) — graphical QA comparison
  vs velors 0.7.2 (not the Bedrock renderer; phone = ground truth)
- [GENERATION.md](GENERATION.md) — world generation status and
  reference provenance
- [MOB_AI.md](MOB_AI.md) — mob AI status
- [VANILLA_GAPS.md](VANILLA_GAPS.md) — known vanilla-parity gaps
- [CONSOLE_SPEC.md](CONSOLE_SPEC.md) — console design spec
  (implemented: `$ ` prompt, dim `HH:MM:SS`, coloured levels, help paging)
- [CONFIGURATION.md](CONFIGURATION.md) — every `server.properties` key
- [PLUGINS.md](PLUGINS.md) — Plugin API reference (Rust/Python/Go/PHP)
- Tutorials: [Python](tutorials/plugin-python.md) ·
  [Go](tutorials/plugin-go.md) · [PHP](tutorials/plugin-php.md) ·
  [Rust](tutorials/plugin-rust.md)
- [../ARCHITECTURE.md](../ARCHITECTURE.md) — threading model & modules
- [ARCHITECTURE_COMPARISON.md](ARCHITECTURE_COMPARISON.md) — velors vs
  Paper/Folia, Pumpkin, PocketMine-MP, BDS, PowerNukkitX,
  LeviLamina/Endstone (honest comparison)
- [PLUGIN_API_DESIGN.md](PLUGIN_API_DESIGN.md) — plugin API research/design
- [../RELEASE_NOTES.md](../RELEASE_NOTES.md) — release notes & known limits

Examples live in `examples/plugins/hello-{python,go,php,rust}/`.
