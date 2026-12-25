# Showcase

The official velors Plugin API showcase, written in Python. One plugin demonstrates the main building blocks plugin developers use every day.

## Features

- Scoreboard sidebar and boss bar updates
- Forms and custom JSON UI
- Custom mob AI registration and spawning
- Commands, events, scheduler and key-value storage
- Player, world and entity host API calls

## Install

Copy the `examples/plugins/showcase-python/` folder into your velors `plugins/` directory and start the server. Requires Python 3 on the host (velors runs Python plugins as subprocesses).

## Commands

| Command | Description |
| --- | --- |
| `/showcase` | Open the showcase menu |
| `/showcase ai` | Try the custom mob AI demo |
| `/showcase form` | Open the form demo |
| `/showcase ui` | Open the custom JSON UI demo |

## Learn from it

Read `main.py` next to the [Plugin API documentation](https://velors-mc.github.io/VeloRS/docs/) — every feature in this plugin maps to a documented host call, event or UI helper.
