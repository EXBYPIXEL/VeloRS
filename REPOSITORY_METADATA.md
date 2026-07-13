# Repository Metadata (Setup Reference)

This file is a setup reference for configuring the GitHub repository's non-file settings. It's not part of the public documentation set — you can delete it once you've applied these settings, or keep it in a private notes location.

## Repository Description

> A Minecraft: Bedrock Edition server software written in Rust — independent networking, world engine, and plugin API, with a PocketMine-style compatibility layer for porting existing plugins.

## Repository Topics

```
rust
minecraft
minecraft-server
bedrock-edition
gameserver
raknet
game-server
async
tokio
ecs
pocketmine
plugin-api
gamedev
```

## GitHub Social Preview

Suggested social preview image: a dark-background (#0f1115) card at 1280×640, featuring the hero mark/wordmark used at the top of the README (orange/amber triangular icon + "VeloRS" wordmark), with the tagline "A Minecraft: Bedrock Edition server, written in Rust" beneath it, and small iconography for RakNet / ECS / multi-protocol along the bottom edge, consistent with the README hero SVG's color palette (`#e07a3f`, `#f2b134`, `#4fbf71`, `#3f7de0` on `#0f1115`/`#1b1f2a`).

Set under **Settings → General → Social preview**.

## GitHub Discussions — Suggested Categories

| Category | Format | Purpose |
|---|---|---|
| **Announcements** | Announcement | Release notes, maintainer updates |
| **Q&A** | Q&A | General usage/setup questions |
| **Ideas** | Open-ended discussion | Roadmap and feature discussion before formal issues |
| **Plugin Development** | Open-ended discussion | Plugin API questions, showcase, PMMP compatibility questions |
| **Show and Tell** | Open-ended discussion | Community servers, plugins, tooling built on VeloRS |

## Suggested Repository Settings

- **Default branch:** `main`
- **Squash merge** as the default merge strategy, with PR title used as the commit message
- **Require status checks to pass before merging** (CI: fmt, clippy, test)
- **Issues:** enabled, with templates in `.github/ISSUE_TEMPLATE/`
- **Discussions:** enabled, categories as above
- **Wiki:** disabled (docs live in `docs/` so they're versioned with the code)
