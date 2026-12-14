# velors v0.3.0

Fast, multithreaded Minecraft Bedrock 1.21.50 (protocol 766) server in Rust.

## Highlights
- Vanilla-like world generation: 64 overworld biomes, 5 nether biomes, End islands; 20 structure types (villages from real vanilla templates, temples, outpost, mansion, monument, ancient city, trail ruins, fortress, bastion, end city, ...)
- 23 mobs with AI, dimensions + portals, 87 commands, full inventory + creative
- Pumpkin-style live console: banner, timestamped/coloured logs with thread name/id + module, tab-completion (Unix), Android launcher app with live in-app log
- Multithreaded: tokio networking, rayon parallel chunk generation + mob AI, dedicated 20 TPS tick thread

## Fixes in this release
- Witch splash potion broken packet (MobEffect trailing byte) + projectile metadata audit
- Mobs floating ~1 block above ground (eye-height offset removed)
- Generation pass: climate octaves/domain warp, terrain spline, biome/feature placement

## Artifacts
- `velors.apk` — Android arm64 launcher (installs as update over PocketRust)
- `velors.exe` — Windows x86-64
- `velors-linux-x86_64` — Linux x86-64

## Honest limits
Candidate build; generation is vanilla-like, not byte-for-byte Mojang.
No Xbox auth/encryption, no persistence yet, villager trading and dragon
fight partial. Console in-game commands are pass-through until a console
command queue lands.
