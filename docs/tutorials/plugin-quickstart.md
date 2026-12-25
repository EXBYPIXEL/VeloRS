# Write a VeloRS plugin quickly

The server already supports PHP 8+, Python, Go and native Rust. The starter generator copies the canonical SDK and creates a manifest with **only** the capabilities the sample uses. It does not install dependencies, download code, or overwrite an existing plugin.

```bash
# Run from the VeloRS checkout. Defaults to PHP.
python3 scripts/new-plugin.py mylobby --language php --output plugins
# Or: --language python | go | rust
```

PHP and Python require their language runtime on the server. Subprocess plugins are desktop/server builds only; the bundled Android APK does not contain those interpreters. For Go/Rust, follow the generated README to build the executable/native library for the server OS. Restart the server or use the existing `/plugins` management commands. Join and try `/mylobby` (hyphens in the plugin ID become underscores in the command).

## PHP: a familiar, small API

```php
<?php
require __DIR__ . '/Velors.php';
use Velors\{PluginBase, On, Command};

final class Lobby extends PluginBase {
    #[On('player.join', phase: 'after')]
    public function onJoin($event): void {
        $player = $event->getPlayer();
        if (!$player) return;
        $player->sendMessage('Welcome, ' . $player->getName());
        $player->sendForm('Lobby', 'Choose an action', ['Kit'],
            function ($p, $response) {
                if ($response === 0) {
                    $p->getInventory()->addItem('minecraft:bread', 5);
                    $p->sendActionBar('Kit received');
                }
            });
    }

    #[Command('lobby', permission: 'mylobby.use')]
    public function lobby($sender, array $args): string {
        $spawn = $this->getWorld()->getSpawn();
        return 'Spawn: ' . $spawn['x'] . ', ' . $spawn['y'] . ', ' . $spawn['z'];
    }
}
(new Lobby())->run();
```

For this extended example add `world_read = true`, `player_write = true` and `ui_forms = true` to `[capabilities]` in the generated manifest. The starter already grants `chat_send` and `player_read`. The host validates every call, and denied or unavailable reads are reported as errors; the convenience methods don't bypass the policy. `Player::getPosition()` is the snapshot in the event/command, not a live network request.

## Common API across SDKs

| Operation | PHP | Python | Go | Rust |
|---|---|---|---|---|
| Player lookup | `$this->getPlayer($name)` | `self.get_player(name)` | `velors.GetPlayer(name)` | `ctx.get_player(name)` |
| Dimension-aware world | `$player->getWorld()` | `player.world` | `p.World()` | `ctx.world(p.dimension)` |
| Block read | `$world->getBlock(x,y,z)` | `world.get_block(x,y,z)` | `w.GetBlock(x,y,z)` | `w.get_block(x,y,z)` |
| Block write | `$world->setBlock(x,y,z,block)` | `world.set_block(x,y,z,block)` | `w.SetBlock(x,y,z,block)` | `w.set_block(x,y,z,block)` |
| Spawn read/write | `getSpawn() / setSpawn(x,y,z)` | `get_spawn() / set_spawn(x,y,z)` | `GetSpawn() / SetSpawn(x,y,z)` | `get_spawn() / set_spawn(x,y,z)` |
| Inventory | `$player->getInventory()` | `player.inventory` | `p.Inventory()` | `ctx.inventory(&p)` |
| Slot update | `setItem(slot,item,count)` | `set_item(slot,item,count)` | `SetItem(slot,item,count)` | `set_item(slot,item,count)` |
| Health | `$player->getHealth()` / `setHealth(n)` | `player.get_health()` / `set_health(n)` | `p.Health()` / `SetHealth(n)` | `ctx.player_health(&p)` / `ctx.set_health(&p,n)` |
| Event availability | `$this->eventInfo(name)` | `self.event_info(name)` | `velors.EventInfo(name)` | `ctx.event_info(name)` |

Go and Rust return their usual raw object/JSON shape for reads and queued results; PHP and Python unwrap some read fields for ergonomics. `world.get_spawn`/`world.set_spawn` support the Overworld only (dimension 0), require `world.read`/`world.write`, and enforce bounded coordinates. All mutations remain queued; check `queued` and `cancelled` rather than assuming application. No API compatibility with original PocketMine PHAR files is implied.

New event example: `world.spawn_change` before handlers may cancel or rewrite `spawn_position` (all three coordinates). After events from plugin calls mean queued; after `/setworldspawn` means applied. Consult `events.info`/`events.counts` to distinguish implemented phases from catalog-only events.

For the remaining host calls, capabilities and protocol details, see [Plugin API](../PLUGINS.md).
