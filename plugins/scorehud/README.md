# ScoreHud

A ScoreHud-style sidebar scoreboard plugin for [VeloRS](https://github.com/EXBYPIXEL/VeloRS), rewritten in PHP. Inspired by [Ifera/ScoreHud](https://github.com/Ifera/ScoreHud) (PocketMine-MP), adapted to the VeloRS subprocess plugin API.

**Author:** RohaM

## Features

- Live sidebar scoreboard rendered through the `scoreboard.*` host API
- 12 placeholder tags resolved every refresh: `{online}` `{max}` `{motd}` `{version}` `{tps}` `{mspt}` `{tick}` `{time}` `{date}` `{datetime}` `{world_time}` `{weather}`
- Configurable title and lines in `config.toml` (created from `config.default.toml` on first load), `\n`-separated lines, empty line = spacer
- Ampersand color codes (`&a`, `&l`, `&r`, ...) translated to Bedrock section codes
- Efficient diff rendering: only changed lines are re-queued each update
- `/scorehud [toggle|reload|status]` command, works from console and in-game
- Toggle state persisted via KV storage; sidebar re-sent 20 ticks after a player joins
- Tag values that the server has not fed yet render as `?` instead of invented data

## Install

Copy the `plugins/scorehud/` folder into your VeloRS `plugins/` directory and start the server. Requires PHP 8.0+ on the host (VeloRS runs PHP plugins as subprocesses).

## Configuration

`config.toml`:

```toml
title = "&l&bVeloRS &fScoreHud"
update_ticks = 10
lines = """&7Online: &a{online}&7/&f{max}
&7TPS: &a{tps}
&7MSPT: &f{mspt}

&7Weather: &f{weather}
&7World time: &f{world_time}

&f{date}
&7{time}"""
```

- `title` — sidebar header, up to 256 characters
- `update_ticks` — refresh interval in ticks, minimum 5
- `lines` — one sidebar line per `\n`; an empty line renders as a spacer; entries capped at 128 characters

## Commands & permissions

| Command | Permission | Default |
| --- | --- | --- |
| `/scorehud toggle` | `scorehud.use` | everyone |
| `/scorehud status` | `scorehud.use` | everyone |
| `/scorehud reload` | `scorehud.admin` | op |

## Notes

- The VeloRS scoreboard host API has no per-player parameter, so the sidebar is global and per-player stat tags are not provided.
- Values come from `server.info`, `server.tps` (via the server snapshot), `players.list`, `world.get_time` and `world.get_weather`; missing reads show `?`.

Maintained with the velors team.
