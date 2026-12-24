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
 *           $sender->sendSimpleForm("Hi", "Pick one", ["A", "B"],
 *               function (FormResponse $r): void {
 *                   if (!$r->closed) $this->logger->info("{$r->playerName} chose {$r->button}");
 *               });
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

    public function hasPermission(string $node): bool {
        $r = $this->plugin->hostCall("player.has_permission",
            ["player" => $this->name, "node" => $node, "op" => $this->op]);
        return (bool)($r["result"] ?? false);
    }

    /** Send a raw form (type/title/content/buttons/elements); the answer
     * arrives on the optional callback as a FormResponse. Returns form_id. */
    public function sendForm(array $args, ?callable $callback = null): ?int {
        return $this->plugin->sendForm($this, $args, $callback);
    }

    public function sendSimpleForm(string $title, string $content,
                                   array $buttons,
                                   ?callable $callback = null): ?int {
        return $this->plugin->simpleForm($this, $title, $content,
            $buttons, $callback);
    }

    public function sendModalForm(string $title, string $content,
                                  string $yesButton = "Yes",
                                  string $noButton = "No",
                                  ?callable $callback = null): ?int {
        return $this->plugin->modalForm($this, $title, $content,
            $yesButton, $noButton, $callback);
    }

    public function sendCustomForm(string $title, array $elements,
                                   ?callable $callback = null): ?int {
        return $this->plugin->customForm($this, $title, $elements,
            $callback);
    }
}

final class FormResponse {
    /** Player that answered (a name-only stub when the payload had no record). */
    public Player $player;
    /** Responder name, always available. */
    public string $playerName;
    /** The form_id returned by player.send_form. */
    public int $formId;
    /** True when the player dismissed the form without answering. */
    public bool $closed;
    /** simple/modal: chosen button index, else null. */
    public ?int $button;
    /** custom: submitted element values, else null. */
    public ?array $values;
    /** The raw response payload (int, array or null). */
    public mixed $raw;

    public function __construct(PluginBase $plugin, array $data) {
        $p = $data["player"] ?? null;
        if (is_array($p)) {
            $this->player = new Player($plugin, $p);
        } else {
            $this->player = new Player($plugin, ["name" => (string)($p ?? "")]);
        }
        $this->playerName = $this->player->name;
        $this->formId = (int)($data["form_id"] ?? 0);
        $this->closed = (bool)($data["closed"] ?? false);
        $raw = $data["response"] ?? null;
        $this->raw = $raw;
        $this->button = is_int($raw) ? $raw : null;
        $this->values = is_array($raw) ? $raw : null;
    }

    public function hasAnswer(): bool {
        return !$this->closed;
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
    /** Pending form answers: form_id -> callback. */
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
            $msg = $this->readMessage();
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

    public function schedule(callable $fn, string $call, array $kw): ?int {
        $name = "task-" . (++$this->taskSeq);
        $this->tasks[$name] = $fn;
        $r = $this->hostCall($call, array_merge(["name" => $name], $kw));
        return isset($r["task_id"]) ? (int)$r["task_id"] : null;
    }

    // -- forms: send + one-shot answer callbacks --

    /** Normalize a player argument (Player or name) to the responder name. */
    public function playerName(mixed $player): string {
        if ($player instanceof Player) {
            return $player->name;
        }
        return (string)$player;
    }

    /** Send a raw form (type/title/content/buttons/elements...). The answer
     * arrives exactly once on the optional callback as a FormResponse
     * (closed=true when the player dismissed it). Returns the form_id,
     * or null when the host refused the send. */
    public function sendForm(mixed $player, array $args,
                             ?callable $callback = null): ?int {
        $args["player"] = $this->playerName($player);
        $r = $this->hostCall("player.send_form", $args);
        $formId = $r["form_id"] ?? null;
        if ($formId === null || $formId === false) {
            return null;
        }
        $id = (int)$formId;
        if ($callback !== null) {
            $this->formCallbacks[$id] = $callback;
        }
        return $id;
    }

    /** simple form: buttons is a list of strings (or text/image maps). */
    public function simpleForm(mixed $player, string $title, string $content,
                               array $buttons, ?callable $callback = null): ?int {
        return $this->sendForm($player, [
            "type" => "simple", "title" => $title,
            "content" => $content, "buttons" => $buttons,
        ], $callback);
    }

    /** modal form: two buttons; the callback's button index is 0 or 1. */
    public function modalForm(mixed $player, string $title, string $content,
                              string $yesButton = "Yes", string $noButton = "No",
                              ?callable $callback = null): ?int {
        return $this->sendForm($player, [
            "type" => "modal", "title" => $title,
            "content" => $content, "button1" => $yesButton,
            "button2" => $noButton,
        ], $callback);
    }

    /** custom form: elements is a list of label/input/toggle/slider/
     * dropdown/step_slider maps; the callback receives the values array. */
    public function customForm(mixed $player, string $title, array $elements,
                               ?callable $callback = null): ?int {
        return $this->sendForm($player, [
            "type" => "custom", "title" => $title,
            "elements" => $elements,
        ], $callback);
    }

    /** Drop a pending callback (the form answer is then ignored). */
    public function cancelFormCallback(int $formId): void {
        unset($this->formCallbacks[$formId]);
    }

    /** Implicit form.response listener (registered by scan()): routes the
     * answer to the one-shot callback registered with the send call. */
    private function velorsFormResponseRouter(Event $e): void {
        $formId = (int)($e->data["form_id"] ?? 0);
        $callback = $this->formCallbacks[$formId] ?? null;
        if ($callback === null) {
            return;
        }
        unset($this->formCallbacks[$formId]);
        try {
            $callback(new FormResponse($this, $e->data));
        } catch (\Throwable $ex) {
            fwrite(STDERR, "form callback error: {$ex->getMessage()}\n");
        }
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
        // Implicit form.response listener: the server only delivers the
        // answer to plugins that registered for it, so the one-shot
        // callback registry needs this always-on subscription.
        $listeners[] = [
            "event" => "form.response", "phase" => "after",
            "priority" => "normal", "ignore_cancelled" => false,
            "_method" => "velorsFormResponseRouter",
        ];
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
