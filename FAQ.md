# Frequently Asked Questions

## General

**What is VeloRS?**
A server software implementation for Minecraft: Bedrock Edition, written in Rust. It implements Bedrock's networking protocol, world storage, and gameplay systems as an independent codebase — it doesn't wrap or depend on Mojang's server binaries.

**Is VeloRS affiliated with Mojang or Microsoft?**
No. VeloRS is an independent, community project and is not endorsed by or affiliated with Mojang Studios or Microsoft.

**What platforms does VeloRS run on?**
Linux, Windows, and macOS, on both x86_64 and aarch64. See [docs/getting-started.md](docs/getting-started.md) for build and install instructions.

**Is VeloRS ready for production use?**
Core systems are functional, but gameplay parity with vanilla Bedrock is still in progress — see [ROADMAP.md](ROADMAP.md) for what's implemented versus planned. We'd recommend testing thoroughly against your specific use case before relying on it for a public server.

## Compatibility

**Can I use my existing PocketMine-MP plugins?**
Not directly — VeloRS doesn't run a PHP runtime. The [PocketMine compatibility layer](docs/plugin-api.md#pocketmine-compatibility) is aimed at making it easier to **port** PMMP-style plugin logic to a native VeloRS plugin by keeping the API shape (events, permissions, lifecycle) familiar during the port.

**Which Bedrock client versions are supported?**
VeloRS supports a range of recent protocol versions concurrently — see the supported version table in [docs/getting-started.md](docs/getting-started.md), which is kept current as new versions are added.

**Can players on different game versions join the same world?**
Yes, as long as their protocol versions are both within VeloRS's supported range and don't diverge on features that can't be translated (this is called out per-version in the docs when it applies).

**Will my world from another Bedrock-compatible server work with VeloRS?**
World storage uses a LevelDB-backed layout compatible with Bedrock's on-disk chunk format, so in most cases yes — see [docs/getting-started.md](docs/getting-started.md#importing-an-existing-world) for the import process and caveats.

## Plugins & Development

**What language are plugins written in?**
Native VeloRS plugins are written in Rust and compiled as dynamic libraries. See [docs/plugin-api.md](docs/plugin-api.md).

**Is the plugin API stable?**
Not yet — VeloRS is pre-1.0, and the plugin API can still have breaking changes between minor versions, though we try to minimize them and note them in `CHANGELOG.md`. API stability is a stated goal for the 1.0 milestone (see [ROADMAP.md](ROADMAP.md)).

**How do I report a bug?**
Open an issue using the bug report template — see [SUPPORT.md](SUPPORT.md) for what to include.

**How do I report a security vulnerability?**
Please don't use a public issue for this — see [SECURITY.md](SECURITY.md) for the private reporting process.

## Performance

**How many players can a VeloRS server handle?**
This depends heavily on hardware, view distance, and world complexity (redstone-equivalent circuitry and entity density are usually the limiting factors, not raw player count). See [docs/performance.md](docs/performance.md) for the current benchmarking methodology and how to run the suite against your own hardware.

**Does VeloRS use multiple threads?**
Yes — the ECS scheduler parallelizes independent systems across a worker pool, and chunk generation/serialization runs off the main tick thread. See [ARCHITECTURE.md](ARCHITECTURE.md#ecs-scheduling-model) for details.

## Contributing

**How can I help?**
See [CONTRIBUTING.md](CONTRIBUTING.md) — there's a list of good starting areas at the bottom of that document, and issues tagged `good-first-issue`.

**Where do feature discussions happen?**
[GitHub Discussions → Ideas](https://github.com/EXBYPIXEL/VeloRS/discussions/categories/ideas), before significant implementation work starts.
