<?php
declare(strict_types=1);

/**
 * velors Plugin SDK for PHP (subprocess JSON-RPC transport).
 * PocketMine-shaped, minimal boilerplate:
 *
 *   require __DIR__ . '/Velors.php';
 *   use Velors\{PluginBase, On, Command};
 *
 *   final class Hello extends PluginBase {
 *       #[On("player.chat")]
 *       public function chat($e): void {
 *           if ($e->message === "ping") $e->player->sendMessage("pong!");
 *       }
 *       #[Command("hello", description: "Say hello")]
 *       public function hello($sender, array $args): string {
 *           return "Hello, {$sender->name}!";
 *       }
 *   }
 *   (new Hello())->run();
 *
 * Copy this file next to main.php. stdout is the protocol channel;
 * echo goes to the server log via STDERR redirection in run().
 * Full API: docs/PLUGINS.md. Requires PHP 8.0+ (attributes).
 */

namespace Velors;

#[\Attribute(\Attribute::TARGET_METHOD)]
final class On {
    public function __construct(
        public string $event,
        public string $phase = "before",
        public string $priority = "normal",
        public bool $ignoreCancelled = false,
    ) {}
}

#[\Attribute(\Attribute::TARGET_METHOD)]
final class Command {
    public function __construct(
        public string $name,
        public string $description = "",
        public string $usage = "",
        public array $aliases = [],
        public ?string $permission = null,
        public array $params = [],
    ) {}
}

final class Player {
    public int $id;
    public string $name;
    public bool $op;
    public int $gamemode;
    public int $dimension;
    public array $position;

    public function __construct(private PluginBase $plugin, array $data) {
        $this->id = (int)($data["id"] ?? 0);
        $this->name = (string)($data["name"] ?? "");
        $this->op = (bool)($data["op"] ?? false);
        $this->gamemode = (int)($data["gamemode"] ?? 0);
        $this->dimension = (int)($data["dimension"] ?? 0);
        $this->position = $data["position"] ?? [];
    }

    public function sendMessage(string $message): void {
        $this->plugin->hostCall("player.send_message",
            ["player" => $this->name, "message" => $message]);
    }

    public function sendTitle(string $title, string $subtitle = ""): void {
        $this->plugin->hostCall("player.send_title",
            ["player" => $this->name, "title" => $title,
             "subtitle" => $subtitle]);
    }

    public function give(string $item, int $count = 1): void {
        $this->plugin->hostCall("player.give",
            ["player" => $this->name, "item" => $item, "count" => $count]);
    }

    public function teleport(float $x, float $y, float $z): void {
        $this->plugin->hostCall("player.teleport",
            ["player" => $this->name,
             "position" => ["x" => $x, "y" => $y, "z" => $z]]);
    }

    public function kick(string $reason = "Kicked by a plugin"): void {
        $this->plugin->hostCall("player.kick",
            ["player" => $this->name, "reason" => $reason]);
    }

    public function getName(): string { return $this->name; }
    public function getPosition(): array { return $this->position; }
    public function getWorld(): World { return new World($this->plugin, $this->dimension); }
    public function getInventory(): Inventory { return new Inventory($this->plugin, $this->name); }
    public function getHealth(): float {
        return (float)$this->plugin->hostCall("player.health", ["player" => $this->name])["health"];
    }
    public function setHealth(float $health): array {
        return $this->plugin->hostCall("player.set_health", ["player" => $this->name, "health" => $health]);
    }
    public function setGamemode(int $gamemode): array {
        return $this->plugin->hostCall("player.set_gamemode", ["player" => $this->name, "gamemode" => $gamemode]);
    }
    public function getFood(): int {
        return (int)$this->plugin->hostCall("player.food", ["player" => $this->name])["food"];
    }
    public function setFood(int $food): array {
        return $this->plugin->hostCall("player.set_food", ["player" => $this->name, "food" => $food]);
    }
    public function addXp(int $amount): array {
        return $this->plugin->hostCall("player.add_xp", ["player" => $this->name, "amount" => $amount]);
    }
    public function sendActionBar(string $message): void {
        $this->plugin->hostCall("player.send_actionbar", ["player" => $this->name, "message" => $message]);
    }
    public function sendToast(string $title, string $message = ""): void {
        $this->plugin->toast($this, $title, $message);
    }
    public function sendForm(string $title, string $content = "", array $buttons = [], ?callable $onResponse = null): ?int {
        return $this->plugin->simpleForm($this, $title, $content, $buttons, $onResponse);
    }
    public function sendModal(string $title, string $content = "", string $yes = "Yes", string $no = "No", ?callable $onResponse = null): ?int {
        return $this->plugin->modalForm($this, $title, $content, $yes, $no, $onResponse);
    }
    public function sendCustomForm(string $title, array $elements, ?callable $onResponse = null): ?int {
        return $this->plugin->customForm($this, $title, $elements, $onResponse);
    }
    public function setSidebar(string $title, array $lines): void { $this->plugin->sidebar($this, $title, $lines); }
    public function clearSidebar(): void { $this->plugin->clearSidebar($this); }

    public function hasPermission(string $node): bool {
        $r = $this->plugin->hostCall("player.has_permission",
            ["player" => $this->name, "node" => $node, "op" => $this->op]);
        return (bool)($r["result"] ?? false);
    }
}

/** Dimension-aware block access. World spawn is Overworld-only. */
final class World {
    public function __construct(private PluginBase $plugin, public int $dimension = 0) {}
    public function getBlock(int $x, int $y, int $z): array {
        return $this->plugin->hostCall("world.get_block", ["x" => $x, "y" => $y, "z" => $z, "dimension" => $this->dimension]);
    }
    public function setBlock(int $x, int $y, int $z, string $block): array {
        return $this->plugin->hostCall("world.set_block", ["position" => compact("x", "y", "z"), "block" => $block, "dimension" => $this->dimension]);
    }
    public function getSpawn(): array {
        return $this->plugin->hostCall("world.get_spawn", ["dimension" => $this->dimension])["position"];
    }
    public function setSpawn(float $x, float $y, float $z): array {
        return $this->plugin->hostCall("world.set_spawn", ["position" => compact("x", "y", "z"), "dimension" => $this->dimension]);
    }
    public function getBiome(int $x, int $z): array {
        return $this->plugin->hostCall("world.get_biome", ["x" => $x, "z" => $z, "dimension" => $this->dimension]);
    }
}

final class Inventory {
    public function __construct(private PluginBase $plugin, private string $player) {}
    public function getContents(): array {
        return $this->plugin->hostCall("player.inventory", ["player" => $this->player])["inventory"];
    }
    public function setItem(int $slot, string $item, int $count = 1): array {
        return $this->plugin->hostCall("inventory.set_item", ["player" => $this->player, "slot" => $slot, "item" => $item, "count" => $count]);
    }
    public function addItem(string $item, int $count = 1): array {
        return $this->plugin->hostCall("player.give", ["player" => $this->player, "item" => $item, "count" => $count]);
    }
    public function removeItem(string $item, int $count = 1): array {
        return $this->plugin->hostCall("inventory.remove_item", ["player" => $this->player, "item" => $item, "count" => $count]);
    }
    public function clear(): array {
        return $this->plugin->hostCall("inventory.clear", ["player" => $this->player]);
    }
}

final class Event {
    public array $data;
    public ?Player $player = null;

    public function __construct(
        private PluginBase $plugin,
        public string $name,
        array $data,
    ) {
        $this->data = $data;
        if (isset($data["player"]) && is_array($data["player"])) {
            $this->player = new Player($plugin, $data["player"]);
        }
    }

    public function __get(string $key): mixed {
        return $this->data[$key] ?? null;
    }

    public function __set(string $key, mixed $value): void {
        $this->data[$key] = $value;
    }

    public function cancel(): void {
        $this->data["cancelled"] = true;
    }
    public function isCancelled(): bool { return (bool)($this->data["cancelled"] ?? false); }
    public function getPlayer(): ?Player { return $this->player; }
    public function setCancelled(bool $cancelled = true): void { $this->data["cancelled"] = $cancelled; }
}

final class Logger {
    public function __construct(private PluginBase $plugin) {}
    public function info(string $m): void { $this->log("info", $m); }
    public function warn(string $m): void { $this->log("warn", $m); }
    public function error(string $m): void { $this->log("error", $m); }
    private function log(string $level, string $m): void {
        try {
            $this->plugin->hostCall("log",
                ["level" => $level, "message" => $m]);
        } catch (\Throwable) {
            fwrite(STDERR, "[$level] $m\n");
        }
    }
}

final class Scheduler {
    public function __construct(private PluginBase $plugin) {}

    public function runLater(callable $fn, int $delayTicks = 1): ?int {
        return $this->plugin->schedule($fn, "scheduler.run_later",
            ["delay_ticks" => $delayTicks]);
    }

    public function runTimer(callable $fn, int $delayTicks = 1,
                             int $periodTicks = 20): ?int {
        return $this->plugin->schedule($fn, "scheduler.run_timer",
            ["delay_ticks" => $delayTicks, "period_ticks" => $periodTicks]);
    }

    public function runAsyncLater(callable $fn, int $delayMs = 1000): ?int {
        return $this->plugin->schedule($fn, "scheduler.run_async_later",
            ["delay_ms" => $delayMs]);
    }

    public function runAsyncTimer(callable $fn, int $delayMs = 1000,
                                  int $periodMs = 1000): ?int {
        return $this->plugin->schedule($fn, "scheduler.run_async_timer",
            ["delay_ms" => $delayMs, "period_ms" => $periodMs]);
    }

    public function cancel(int $taskId): void {
        $this->plugin->hostCall("scheduler.cancel", ["task_id" => $taskId]);
    }
}

abstract class PluginBase {
    public Logger $logger;
    public Scheduler $scheduler;
    public array $info = [];
    public array $config = [];

    private int $nextId = 1;
    private array $pending = [];
    private array $tasks = [];
    private int $taskSeq = 0;
    private array $services = [];
    private array $listeners = [];
    private array $commands = [];
    private array $formCallbacks = [];

    public function __construct() {
        $this->logger = new Logger($this);
        $this->scheduler = new Scheduler($this);
    }

    public function onLoad(): void {}
    public function onEnable(): void {}
    public function onDisable(): void {}

    // -- host API --
    public function hostCall(string $call, array $args = []): array {
        $id = $this->nextId++;
        $this->send(["jsonrpc" => "2.0", "id" => $id,
                     "method" => "host.call",
                     "params" => ["call" => $call, "args" => $args]]);
        while (true) {
            // A reentrant host call inside an inline event may have queued
            // our response while it waited for its own request ID.
            $msg = null;
            foreach ($this->pending as $i => $queued) {
                if (($queued["id"] ?? null) === $id && !isset($queued["method"])) {
                    $msg = $queued;
                    array_splice($this->pending, $i, 1);
                    break;
                }
            }
            $msg ??= $this->readMessage();
            if ($msg === null) {
                throw new \RuntimeException("server closed the plugin pipe");
            }
            if (($msg["id"] ?? null) === $id && !isset($msg["method"])) {
                if (isset($msg["error"])) {
                    throw new \RuntimeException(
                        $msg["error"]["message"] ?? $call);
                }
                $result = $msg["result"] ?? [];
                return is_array($result) ? $result : ["value" => $result];
            }
            if (isset($msg["method"])) {
                // Interleaved request (e.g. service.call into this
                // same plugin): dispatch inline, no deadlock.
                try {
                    $result = $this->dispatch(
                        $msg["method"], $msg["params"] ?? [],
                        $this->listeners, $this->commands);
                } catch (\Throwable $e) {
                    $result = ["error" => $e->getMessage()];
                }
                if (isset($msg["id"])) {
                    $this->send(["jsonrpc" => "2.0", "id" => $msg["id"],
                                 "result" => $result]);
                }
                continue;
            }
            $this->pending[] = $msg;
        }
    }

    public function broadcast(string $message): void {
        $this->hostCall("broadcast", ["message" => $message]);
    }

    public function serverInfo(): array {
        return $this->hostCall("server.info");
    }

    /** @return Player[] */
    public function players(): array {
        $list = $this->hostCall("players.list");
        return array_map(fn($p) => new Player($this, $p), $list);
    }

    public function getPlayer(string $name): Player {
        return new Player($this, $this->hostCall("player.get", ["player" => $name]));
    }
    /** @return Player[] */
    public function getOnlinePlayers(): array { return $this->players(); }
    public function getWorld(int $dimension = 0): World { return new World($this, $dimension); }
    public function eventInfo(string $event): array { return $this->hostCall("events.info", ["event" => $event]); }
    public function eventCounts(): array { return $this->hostCall("events.counts"); }

    public function getConfig(): array {
        $this->config = $this->hostCall("config.get");
        return $this->config;
    }

    public function kvGet(string $key, mixed $default = null): mixed {
        $v = $this->hostCall("kv.get", ["key" => $key])["value"] ?? null;
        return $v === null ? $default : $v;
    }

    public function kvSet(string $key, mixed $value): void {
        $this->hostCall("kv.set", ["key" => $key, "value" => $value]);
    }

    public function kvHas(string $key): bool {
        return (bool)($this->hostCall("kv.has", ["key" => $key])["has"] ?? false);
    }

    public function kvClear(): void {
        $this->hostCall("kv.clear", []);
    }

    /** Read a text file from this plugin's data folder. */
    public function fileRead(string $path): ?string {
        return $this->hostCall("files.read", ["path" => $path])["content"] ?? null;
    }

    public function fileWrite(string $path, string $content): void {
        $this->hostCall("files.write", ["path" => $path, "content" => $content]);
    }

    public function fileList(string $path = ""): array {
        return $this->hostCall("files.list", ["path" => $path])["entries"] ?? [];
    }

    public function fileExists(string $path): bool {
        return (bool)($this->hostCall("files.exists", ["path" => $path])["exists"] ?? false);
    }

    public function fileDelete(string $path): void {
        $this->hostCall("files.delete", ["path" => $path]);
    }

    public function serviceExists(string $name): bool {
        return (bool)($this->hostCall("services.exists", ["name" => $name])["exists"] ?? false);
    }

    public function unregisterService(string $name): void {
        $this->hostCall("services.unregister", ["name" => $name]);
    }

    public function registerService(string $name, callable $fn,
                                    string $version = "1.0",
                                    int $priority = 0): void {
        $this->services[$name] = $fn;
        $this->hostCall("services.register",
            ["name" => $name, "version" => $version,
             "priority" => $priority]);
    }

    public function callService(string $name, string $method,
                                mixed $payload = null): array {
        return $this->hostCall("services.call",
            ["name" => $name, "method" => $method, "payload" => $payload]);
    }

    // -- UI + plugin AI --------------------------------------
    // Forms with PocketMine-style response callbacks: the
    // callback receives (Player $player, $response) where
    // $response is the button index / bool / values array, or
    // null when the player closed the form.
    private function sendForm(string $player, array $form,
                              ?callable $onResponse): ?int {
        $r = $this->hostCall("player.send_form",
            array_merge(["player" => $player], $form));
        $id = isset($r["form_id"]) ? (int)$r["form_id"] : null;
        if ($onResponse !== null && $id !== null) {
            $this->formCallbacks[$id] = $onResponse;
        }
        return $id;
    }

    public function simpleForm(Player|string $player, string $title,
                               string $content = "",
                               array $buttons = [],
                               ?callable $onResponse = null): ?int {
        return $this->sendForm(
            $player instanceof Player ? $player->name : $player,
            ["type" => "simple", "title" => $title,
             "content" => $content, "buttons" => $buttons],
            $onResponse);
    }

    public function modalForm(Player|string $player, string $title,
                              string $content = "",
                              string $button1 = "Yes",
                              string $button2 = "No",
                              ?callable $onResponse = null): ?int {
        return $this->sendForm(
            $player instanceof Player ? $player->name : $player,
            ["type" => "modal", "title" => $title,
             "content" => $content, "button1" => $button1,
             "button2" => $button2], $onResponse);
    }

    public function customForm(Player|string $player, string $title,
                               array $elements,
                               ?callable $onResponse = null): ?int {
        return $this->sendForm(
            $player instanceof Player ? $player->name : $player,
            ["type" => "custom", "title" => $title,
             "elements" => $elements], $onResponse);
    }

    /** Per-player sidebar in one call (max 15 lines, diffed). */
    public function sidebar(Player|string $player, string $title,
                            array $lines): void {
        $this->hostCall("ui.sidebar", [
            "player" => $player instanceof Player
                ? $player->name : $player,
            "title" => $title, "lines" => array_values($lines)]);
    }

    public function clearSidebar(Player|string $player): void {
        $this->hostCall("ui.clear_sidebar", [
            "player" => $player instanceof Player
                ? $player->name : $player]);
    }

    public function bossbar(string $id, string $title,
                            float $health = 1.0,
                            string $color = "purple",
                            string $overlay = "progress",
                            ?array $players = null): void {
        $args = ["id" => $id, "title" => $title,
                 "health" => $health, "color" => $color,
                 "overlay" => $overlay];
        if ($players !== null) {
            $args["players"] = $players;
        }
        $this->hostCall("bossbar.show", $args);
    }

    public function hideBossbar(string $id): void {
        $this->hostCall("bossbar.hide", ["id" => $id]);
    }

    public function customUi(Player|string $player, string $screen,
                             array $data = []): void {
        $this->hostCall("ui.custom", [
            "player" => $player instanceof Player
                ? $player->name : $player,
            "screen" => $screen, "data" => $data]);
    }

    public function toast(Player|string $player, string $title,
                          string $message = ""): void {
        $this->hostCall("player.send_toast", [
            "player" => $player instanceof Player
                ? $player->name : $player,
            "title" => $title, "message" => $message]);
    }

    /** Register a named mob-AI profile (goal names or goal
     *  arrays). Data executed by the server tick loop; runs
     *  even when vanilla mob AI is off. */
    public function registerAi(string $name, array $goals): array {
        return $this->hostCall("ai.register",
            ["name" => $name, "goals" => $goals]);
    }

    public function registerAiBase(string $name, string $base,
                                   array $add = [],
                                   array $remove = []): array {
        return $this->hostCall("ai.register",
            ["name" => $name, "base" => $base,
             "add" => $add, "remove" => $remove]);
    }

    /** Spawn a mob; $ai: "own"|"none"|"vanilla:<mob>"|profile
     *  name|goal list|["base"=>..,"add"=>..,"remove"=>..]. */
    public function spawnEntity(string $type, float $x, float $y,
                                float $z, mixed $ai = null): void {
        $args = ["type" => $type,
                 "position" => ["x" => $x, "y" => $y, "z" => $z]];
        if ($ai !== null) {
            $args["ai"] = $ai;
        }
        $this->hostCall("entity.spawn", $args);
    }

    public function setAi(int $entityId, mixed $ai): void {
        $this->hostCall("entity.set_ai",
            ["id" => $entityId, "ai" => $ai]);
    }

    public function schedule(callable $fn, string $call, array $kw): ?int {
        $name = "task-" . (++$this->taskSeq);
        $this->tasks[$name] = $fn;
        $r = $this->hostCall($call, array_merge(["name" => $name], $kw));
        return isset($r["task_id"]) ? (int)$r["task_id"] : null;
    }

    // -- protocol loop --
    private function send(array $msg): void {
        fwrite(STDOUT, json_encode($msg) . "\n");
        fflush(STDOUT);
    }

    private function readMessage(): ?array {
        $line = fgets(STDIN);
        if ($line === false) {
            return null;
        }
        $decoded = json_decode(trim($line), true);
        return is_array($decoded) ? $decoded : [];
    }

    /** @return array{0: array, 1: array} listeners, commands */
    private function scan(): array {
        $listeners = [];
        $commands = [];
        $ref = new \ReflectionClass($this);
        foreach ($ref->getMethods() as $method) {
            foreach ($method->getAttributes(On::class) as $attr) {
                $on = $attr->newInstance();
                $listeners[] = [
                    "event" => $on->event, "phase" => $on->phase,
                    "priority" => $on->priority,
                    "ignore_cancelled" => $on->ignoreCancelled,
                    "_method" => $method->getName(),
                ];
            }
            foreach ($method->getAttributes(Command::class) as $attr) {
                $cmd = $attr->newInstance();
                $commands[] = [
                    "name" => $cmd->name,
                    "description" => $cmd->description,
                    "usage" => $cmd->usage, "aliases" => $cmd->aliases,
                    "permission" => $cmd->permission,
                    "params" => $cmd->params,
                    "_method" => $method->getName(),
                ];
            }
        }
        return [$listeners, $commands];
    }

    public function run(): void {
        [$listeners, $commands] = $this->scan();
        $this->listeners = $listeners;
        $this->commands = $commands;
        while (true) {
            $msg = $this->pending !== []
                ? array_shift($this->pending)
                : $this->readMessage();
            if ($msg === null) {
                return;
            }
            $method = $msg["method"] ?? "";
            $params = $msg["params"] ?? [];
            $id = $msg["id"] ?? null;
            try {
                $result = $this->dispatch(
                    $method, $params, $listeners, $commands);
            } catch (\Throwable $e) {
                fwrite(STDERR, "handler error in $method: {$e->getMessage()}\n");
                if ($id !== null) {
                    $this->send(["jsonrpc" => "2.0", "id" => $id,
                        "error" => ["code" => -32000,
                                    "message" => $e->getMessage()]]);
                }
                continue;
            }
            if ($result === false && $method === "lifecycle.shutdown") {
                return;
            }
            if ($id !== null) {
                $this->send(["jsonrpc" => "2.0", "id" => $id,
                             "result" => $result]);
            }
        }
    }

    private function dispatch(string $method, array $params,
                              array $listeners, array $commands): mixed {
        switch ($method) {
            case "lifecycle.hello":
                $this->info = $params["plugin"] ?? [];
                $this->config = $this->info["config"] ?? [];
                $strip = fn($rows) => array_map(
                    fn($r) => array_merge(
                        array_diff_key($r, ["_method" => 1]),
                        ["handler" => $r["_method"]]), $rows);
                return ["listeners" => $strip($listeners),
                        "commands" => $strip($commands)];
            case "lifecycle.load":
                $this->onLoad();
                return new \stdClass();
            case "lifecycle.enable":
                $this->onEnable();
                return new \stdClass();
            case "lifecycle.disable":
                $this->onDisable();
                return new \stdClass();
            case "lifecycle.shutdown":
                return false;
            case "event.before":
            case "event.after":
                $phase = $method === "event.before" ? "before" : "after";
                if (($params["event"] ?? "") === "form.response"
                    && $phase === "after") {
                    $data = $params["data"] ?? [];
                    $fid = $data["form_id"] ?? null;
                    if ($fid !== null
                        && isset($this->formCallbacks[$fid])) {
                        $cb = $this->formCallbacks[$fid];
                        unset($this->formCallbacks[$fid]);
                        $cb(new Player($this, $data["player"] ?? []),
                            ($data["closed"] ?? false)
                                ? null : ($data["response"] ?? null));
                    }
                }
                $event = new Event($this, $params["event"] ?? "",
                                   $params["data"] ?? []);
                foreach ($listeners as $l) {
                    if ($l["event"] === ($params["event"] ?? "")
                        && $l["phase"] === $phase
                        && (($params["handler"] ?? "") === ""
                            || ($params["handler"] ?? "") === $l["_method"])) {
                        $this->{$l["_method"]}($event);
                    }
                }
                return $event->data;
            case "command.execute":
                foreach ($commands as $c) {
                    if ($c["name"] === ($params["command"] ?? "")) {
                        $sender = new Player(
                            $this, $params["sender"] ?? []);
                        $result = $this->{$c["_method"]}(
                            $sender, $params["args"] ?? []);
                        return ["message" => $result === null
                            ? "" : (string)$result];
                    }
                }
                return ["error" => "unknown command"];
            case "task.run":
                $fn = $this->tasks[$params["name"] ?? ""] ?? null;
                if ($fn !== null) {
                    $fn();
                }
                return new \stdClass();
            case "service.call":
                $fn = $this->services[$params["name"] ?? ""] ?? null;
                if ($fn === null) {
                    return ["error" => "no service"];
                }
                return $fn($params["method"] ?? "",
                           $params["payload"] ?? null);
            default:
                return new \stdClass();
        }
    }
}
