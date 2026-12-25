#!/usr/bin/env python3
"""Generate a self-contained, least-privilege VeloRS plugin starter."""
import argparse
import platform
import re
import shutil
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def write(path, content):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content, encoding="utf-8")


def create_plugin(plugin_id, language, output, target_os):
    if not re.fullmatch(r"[a-z][a-z0-9_-]{1,39}", plugin_id):
        raise ValueError("id must be 2–40 lowercase ASCII letters/digits, '_' or '-', starting with a letter")
    folder = Path(output) / plugin_id
    if folder.exists():
        raise FileExistsError(f"Won't overwrite {folder}")
    folder.mkdir(parents=True)
    cmd = plugin_id.replace("-", "_")
    permission = f"{plugin_id}.use"
    kind = "native" if language == "rust" else "subprocess"
    binary = plugin_id + (".exe" if target_os == "windows" else "")
    rustname = plugin_id.replace("-", "_")
    dylib = {"linux": f"lib{rustname}.so", "windows": f"{rustname}.dll", "macos": f"lib{rustname}.dylib"}[target_os]
    entry = {"php": "main.php", "python": "main.py", "go": binary, "rust": dylib}[language]
    write(folder / "velors-plugin.toml", f'''id = "{plugin_id}"
name = "{plugin_id}"
version = "1.0.0"
api = "0.1"
description = "Starter plugin for VeloRS"

[runtime]
kind = "{kind}"
entry = "{entry}"

[[commands]]
name = "{cmd}"
description = "Say hello"
usage = "/{cmd}"
permission = "{permission}"

[permissions."{permission}"]
description = "Use /{cmd}"
default = "everyone"

[capabilities]
chat_send = true
player_read = true
''')
    build = "No compilation required."
    if language == "php":
        shutil.copyfile(ROOT / "sdk/php/Velors.php", folder / "Velors.php")
        write(folder / "main.php", f'''<?php
declare(strict_types=1);
require __DIR__ . '/Velors.php';
use Velors\\{{PluginBase, On, Command}};

final class Starter extends PluginBase {{
    #[On("player.join", phase: "after")]
    public function onJoin($event): void {{
        $event->player->sendMessage("Welcome, " . $event->player->getName() . "!");
    }}

    #[Command("{cmd}", description: "Say hello", permission: "{permission}")]
    public function hello($sender, array $args): string {{
        return "Hello, " . $sender->getName() . "!";
    }}
}}
(new Starter())->run();
''')
    elif language == "python":
        shutil.copyfile(ROOT / "sdk/python/velors.py", folder / "velors.py")
        write(folder / "main.py", f'''from velors import Plugin, on, command

class Starter(Plugin):
    @on("player.join", phase="after")
    def join(self, event):
        event.player.send_message(f"Welcome, {{event.player.name}}!")

    @command("{cmd}", description="Say hello", permission="{permission}")
    def hello(self, sender, args):
        return f"Hello, {{sender.name}}!"

if __name__ == "__main__":
    Starter().run()
''')
    elif language == "go":
        shutil.copytree(ROOT / "sdk/go", folder / "sdk/go", ignore=shutil.ignore_patterns("*_test.go", "*.exe"))
        write(folder / "go.mod", f'''module {plugin_id}

go 1.21

require velors/sdk v0.0.0
replace velors/sdk => ./sdk/go
''')
        write(folder / "main.go", f'''package main
import velors "velors/sdk"
func main() {{
    velors.OnAfter("player.join", func(e *velors.Event) {{
        e.Player().SendMessage("Welcome, " + e.Player().Name + "!")
    }})
    velors.Command("{cmd}", velors.CommandOpts{{Description: "Say hello", Permission: "{permission}"}}, func(p *velors.Player, args []string) string {{
        return "Hello, " + p.Name + "!"
    }})
    velors.Run()
}}
''')
        build = f"Run `go build -o {binary} .` from this folder on the target OS."
    elif language == "rust":
        (folder / "sdk/rust/src").mkdir(parents=True)
        shutil.copyfile(ROOT / "sdk/rust/Cargo.toml", folder / "sdk/rust/Cargo.toml")
        shutil.copyfile(ROOT / "sdk/rust/src/lib.rs", folder / "sdk/rust/src/lib.rs")
        write(folder / "Cargo.toml", f'''[workspace]
[package]
name = "{plugin_id}"
version = "1.0.0"
edition = "2021"

[lib]
crate-type = ["cdylib"]

[dependencies]
velors-plugin-sdk = {{ path = "sdk/rust" }}

[profile.release]
panic = "unwind"
''')
        write(folder / "src/lib.rs", f'''use velors_plugin_sdk::*;

#[derive(Default)]
struct Starter;
impl Plugin for Starter {{
    const EVENTS: &'static [EventSpec] = &[EventSpec::after("player.join")];
    const COMMANDS: &'static [CommandSpec] = &[
        CommandSpec::new("{cmd}", "Say hello").permission("{permission}"),
    ];
    fn on_join(&mut self, ctx: &mut Context, e: &mut JoinEvent) {{
        ctx.send_message(&e.player, &format!("Welcome, {{}}!", e.player.name));
    }}
    fn on_command(&mut self, _ctx: &mut Context, cmd: &CommandContext) -> Result<String, String> {{
        Ok(format!("Hello, {{}}!", cmd.sender.name))
    }}
}}
export_plugin!(Starter);
''')
        build = f"Run `cargo build --release` on the target OS; copy `target/release/{dylib}` into this folder. Native plugins are trusted code."
    else:
        raise ValueError("Unsupported language")
    write(folder / "README.md", f'''# {plugin_id}

Generated by VeloRS. {build}

Copy this folder into your server's `plugins/` directory, restart or reload plugins, then run `/{cmd}` in-game. It also welcomes players on join.

The local SDK is bundled so no external project paths are necessary. Capabilities are explicitly granted in `velors-plugin.toml`; add only those you need. See `docs/PLUGINS.md` in VeloRS for the full API.
''')
    return folder


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("id", help="Unique plugin id")
    parser.add_argument("--language", "--lang", choices=("php", "python", "go", "rust"), default="php")
    parser.add_argument("--output", type=Path, default=Path.cwd())
    current = {"Windows": "windows", "Darwin": "macos"}.get(platform.system(), "linux")
    parser.add_argument("--target-os", choices=("linux", "windows", "macos"), default=current)
    args = parser.parse_args()
    try:
        print(create_plugin(args.id, args.language, args.output, args.target_os))
    except (OSError, ValueError) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    main()
