# Writing a velors plugin in PHP

PHP plugins run as a subprocess (real PHP 8+, composer packages
work) on desktop builds, PocketMine-shaped. Crash-isolated,
hot-reloadable. Full reference: [../PLUGINS.md](../PLUGINS.md).
Example: `examples/plugins/hello-php/`.

## 1. Folder + manifest

```
plugins/my-plugin/
  velors-plugin.toml   # runtime.entry = "main.php"
  main.php
  Velors.php           # copy from sdk/php/Velors.php
  config.default.toml  # optional
```

## 2. Code

```php
<?php
declare(strict_types=1);
require __DIR__ . '/Velors.php';

use Velors\{PluginBase, On, Command};

final class MyPlugin extends PluginBase {
    public function onEnable(): void {
        $this->logger->info("my-plugin enabled");
        $this->scheduler->runTimer(
            fn() => $this->broadcast("hello from my-plugin"),
            20 * 60, 20 * 60);
    }

    #[On("player.join", phase: "after")]
    public function join($e): void {
        $e->player->sendMessage("khosh umadi!");
    }

    #[On("player.chat")]
    public function chat($e): void {
        if ($e->message === "ping") {
            $e->player->sendMessage("pong!");
        }
    }

    #[On("block.break", priority: "high", ignoreCancelled: true)]
    public function protect($e): void {
        if ($e->block === "minecraft:diamond_ore") {
            $e->cancel();
            $e->player->sendMessage("protected!");
        }
    }

    #[Command("kit", description: "Claim a kit",
              permission: "my-plugin.kit")]
    public function kit($sender, array $args): string {
        $sender->give("minecraft:bread", 4);
        return "kit dadi!";
    }
}

(new MyPlugin())->run();
```

## 3. Run it

Copy into `plugins/`, restart or `/plugins reload` (PHP 8+ must be
on PATH as `php`). Config: `$this->config` / `$this->getConfig()`.
State: `$this->kvGet/kvSet`. stdout is the protocol channel — use
`$this->logger`, not `echo`.

## 4. Capabilities, typed args, console, new API

Declare what you use in the manifest (undeclared sensitive calls
are denied; no section = legacy unrestricted):

```toml
[capabilities]
chat_send = true
world_read = true
ui_forms = true
kv = true
config = true
scheduler = true
```

Command params are typed and validated before your handler runs
(`params: ["count:int", "mode:enum(easy|hard):optional"]`).
Commands also run from the server console (`$sender->name ===
"CONSOLE"`) unless the manifest sets `console = false`. World/UI
in a few lines:

```php
$block = $this->hostCall("world.get_block",
    ["x" => 0, "y" => 64, "z" => 0]);
$this->hostCall("player.send_form", [
    "player" => $sender->name, "title" => "Hi",
    "content" => "salam!", "buttons" => ["OK"]]);
// answer arrives as the form.response after-event
```

Reads with no server snapshot/callback data throw
`not_available:` — guard them. Hot reload is transactional:
broken new code rolls back to the running version. Desktop only
(no Android transport yet — see ../PLUGINS.md).
