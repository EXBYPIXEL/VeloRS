# Credits

Velors is an original implementation, but its behavior is grounded in the study of
existing open-source Minecraft server projects and official documentation. No code is
copied verbatim from any of these projects: we read their source to understand *what*
a correct Bedrock server does, then re-design that behavior as idiomatic Rust. Modules
whose logic was informed by a specific project say so in their module-level doc comment.

## Reference projects

| Project | License | What Velors learned from it |
|---|---|---|
| [Pumpkin](https://github.com/Pumpkin-MC/Pumpkin) | MIT | Rust server architecture, workspace layout, async/multithreaded design, config style |
| [PocketMine-MP](https://github.com/pmmp/PocketMine-MP) | LGPL-3.0 | Server structure, session/player lifecycle, movement & PvP validation, inventory transactions, permission system, config surface |
| [pmmp/BedrockProtocol](https://github.com/pmmp/BedrockProtocol) | LGPL-3.0 | Bedrock packet definitions and serialization |
| [pmmp/RakLib](https://github.com/pmmp/RakLib) | LGPL-3.0 | RakNet reliability layers, ordering channels, split packets, congestion handling |
| [Dragonfly](https://github.com/df-mc/dragonfly) | MIT | World/session model, block behavior traits, entity API design |
| [gophertunnel](https://github.com/Sandertv/gophertunnel) | MIT | Login sequence (JWT chain verification), encryption handshake, compression negotiation |
| [go-raknet](https://github.com/Sandertv/go-raknet) | MIT | Minimal readable RakNet transport reference |
| [Paper](https://github.com/PaperMC/Paper) | GPL-3.0 / MIT (patches) | Vanilla gameplay correctness: mob AI, world generation logic, mechanics edge cases |
| [CloudburstMC/Protocol](https://github.com/CloudburstMC/Protocol) | Apache-2.0 | Cross-check for ambiguous Bedrock packet definitions |
| [GeyserMC](https://github.com/GeyserMC/Geyser) | MIT | Block state / item / entity metadata mappings |
| [Mojang/bedrock-protocol-docs](https://github.com/Mojang/bedrock-protocol-docs) | — | Official Bedrock protocol documentation |
| [PrismarineJS/bedrock-protocol](https://github.com/PrismarineJS/bedrock-protocol) | MIT | Protocol reference and scripted-client integration testing |
| [PrismarineJS/minecraft-data](https://github.com/PrismarineJS/minecraft-data) | CC0 / MIT | Machine-readable registry data (blocks, items, biomes, entities) |
| [Valence](https://github.com/valence-rs/valence) | MIT | ECS patterns and packet codegen techniques in Rust |
| [hecs](https://github.com/Ralith/hecs) | Apache-2.0/MIT | Archetypal ECS crate backing `velors-entity` |
| [FerrumC](https://github.com/ferrumc-rs/ferrumc) | MIT | Performance techniques, chunk storage ideas |
| [bedrock-rs](https://github.com/bedrock-crustaceans/bedrock-rs) | MIT | Rust protocol foundation crates |
| [bedrock-crustaceans/raknet](https://github.com/bedrock-crustaceans/raknet) | Apache-2.0 | **Vendored** (commit `798654f`) into `velors-raknet` per the bedrock-rs usage policy, then fixed/hardened against RakLib behavior; original license retained in `crates/velors-raknet/LICENSE-APACHE` |
| [Mojang/leveldb-mcpe](https://github.com/Mojang/leveldb-mcpe) | BSD-3-Clause | Bedrock's LevelDB fork; compressor ids (zlib 2, zlib-raw 4) traced via [Amulet-Team/leveldb-mcpe](https://github.com/Amulet-Team/leveldb-mcpe)'s maintained mirror (the Mojang repo is gone) |
| [rusty-leveldb](https://github.com/dermesser/leveldb-rs) | MIT | Pure-Rust LevelDB used by `velors-world`, with Bedrock's compressors registered via its `CompressorList` |
| [CloudburstMC/Nukkit](https://github.com/CloudburstMC/Nukkit) | GPL-3.0 | Legacy Bedrock server reference for world format & gameplay; the `Normal` terrain generator, improved-Perlin/octave noise, `NukkitRandom`, ore veins, and biome heights guided `velors-world::generator` (logic re-implemented in Rust) |
| [wiki.bedrock.dev](https://wiki.bedrock.dev) | CC BY 4.0 | Community Bedrock technical documentation |
| [Mojang/bedrock-samples](https://github.com/Mojang/bedrock-samples) | Custom (Minecraft usage guidelines) | Canonical vanilla resource/behavior pack JSON schemas |
| [Minecraft Creator Docs](https://learn.microsoft.com/en-us/minecraft/creator/) | — | Official addon & Script API documentation |
| [WaterdogPE](https://github.com/WaterdogPE/WaterdogPE) | GPL-2.0 | Proxy downstream behavior: identity forwarding, transfers |
| Bedrock Dedicated Server | Proprietary (behavioral reference only) | Authoritative observed behavior: packet order, defaults, addon loading |

Velors itself is licensed under the [GNU General Public License v3.0](LICENSE).
