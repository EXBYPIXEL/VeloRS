<?php
declare(strict_types=1);

require __DIR__ . '/Velors.php';

use Velors\Command;
use Velors\Event;
use Velors\On;
use Velors\PluginBase;

final class ScoreHud extends PluginBase {

    private const OBJECTIVE = "scorehud";
    private const SLOT = "sidebar";
    private const ENTRY_MAX = 128;
    private const TITLE_MAX = 256;

    private string $title = "";
    private array $lines = [];
    private int $interval = 10;
    private bool $hidden = false;
    private bool $displayed = false;
    private array $sent = [];

    public function onEnable(): void {
        $this->loadConfig();
        $this->hidden = (bool)$this->kvGet("hidden", false);
        $this->render();
        $this->scheduler->runTimer(
            fn() => $this->render(),
            $this->interval,
            $this->interval
        );
        $this->logger->info($this->hidden
            ? "ScoreHud enabled, sidebar hidden (toggle with /scorehud)"
            : "ScoreHud enabled, " . count($this->lines) . " lines, refresh every {$this->interval} ticks");
    }

    public function onDisable(): void {
        if ($this->displayed) {
            try {
                $this->hostCall("scoreboard.clear_display", ["slot" => self::SLOT]);
            } catch (\Throwable) {
            }
            $this->displayed = false;
            $this->sent = [];
        }
    }

    #[On("player.join", phase: "after")]
    public function onJoin(Event $e): void {
        $this->scheduler->runLater(function () use ($e): void {
            if ($this->hidden) {
                return;
            }
            $name = $e->player?->name ?? "";
            if ($name === "") {
                return;
            }
            $this->sent = [];
            $this->displayed = false;
            $this->render();
        }, 20);
    }

    #[Command("scorehud", description: "Toggle, reload or inspect the ScoreHud sidebar",
              usage: "/scorehud [toggle|reload|status]", permission: "scorehud.use")]
    public function commandScoreHud($sender, array $args): string {
        $action = strtolower(trim((string)($args[0] ?? "toggle")));
        return match ($action) {
            "toggle" => $this->toggle(),
            "reload" => ($sender->name === "CONSOLE" || $sender->op)
                ? $this->reload()
                : "You need op to reload ScoreHud.",
            "status" => $this->status(),
            default => "Usage: /scorehud [toggle|reload|status]",
        };
    }

    private function toggle(): string {
        $this->hidden = !$this->hidden;
        $this->kvSet("hidden", $this->hidden);
        if ($this->hidden) {
            $this->onDisable();
            return "ScoreHud sidebar hidden.";
        }
        $this->render();
        return "ScoreHud sidebar shown.";
    }

    private function reload(): string {
        $this->loadConfig();
        if (!$this->hidden) {
            $this->sent = [];
            $this->displayed = false;
            $this->render();
        }
        return "ScoreHud reloaded: " . count($this->lines) . " lines, refresh every {$this->interval} ticks.";
    }

    private function status(): string {
        return "ScoreHud " . ($this->hidden ? "hidden" : "visible")
            . ", " . count($this->lines) . " lines"
            . ", refresh every {$this->interval} ticks"
            . ", tags: {online} {max} {motd} {version} {tps} {mspt} {tick} {time} {date} {datetime} {world_time} {weather}";
    }

    private function loadConfig(): void {
        $c = $this->getConfig();
        $title = trim((string)($c["title"] ?? ""));
        $this->title = $this->clamp(
            $this->paint($title !== "" ? $title : "&l&bVeloRS &fScoreHud"),
            self::TITLE_MAX
        );
        $this->interval = max(5, (int)($c["update_ticks"] ?? 10));
        $raw = (string)($c["lines"] ?? "");
        $lines = [];
        foreach (preg_split('/\r?\n/', $raw) as $line) {
            $lines[] = $this->clamp($this->paint(trim($line)), self::ENTRY_MAX);
        }
        if (trim(implode("", $lines)) === "") {
            $lines = $this->paintAll([
                "&7Online: &a{online}&7/&f{max}",
                "&7TPS: &a{tps}",
                "&7MSPT: &f{mspt}",
                "",
                "&7Weather: &f{weather}",
                "&7World time: &f{world_time}",
                "",
                "&f{date}",
                "&7{time}",
            ]);
        }
        $this->lines = $lines;
    }

    private function paintAll(array $lines): array {
        return array_map(fn($l) => $this->clamp($this->paint(trim($l)), self::ENTRY_MAX), $lines);
    }

    private function paint(string $text): string {
        return preg_replace('/&([0-9a-fk-or])/i', "\u{00a7}$1", $text) ?? $text;
    }

    private function clamp(string $text, int $max): string {
        preg_match('/^(.{0,' . $max . '})/us', $text, $m);
        return $m[1] ?? $text;
    }

    private function render(): void {
        if ($this->hidden) {
            return;
        }
        try {
            $values = $this->resolve();
        } catch (\Throwable) {
            return;
        }
        $entries = [];
        $spacer = 0;
        $top = count($this->lines);
        foreach ($this->lines as $i => $line) {
            $text = $this->fill($line, $values);
            if ($text === "") {
                $text = str_repeat("\u{00a7}r ", ++$spacer);
            }
            $entries[$top - $i] = $this->clamp($text, self::ENTRY_MAX);
        }
        try {
            $this->hostCall("scoreboard.set_objective", [
                "objective" => self::OBJECTIVE,
                "display_name" => $this->title,
                "slot" => self::SLOT,
            ]);
            $this->displayed = true;
            foreach ($entries as $score => $text) {
                if (($this->sent[$score] ?? null) === $text) {
                    continue;
                }
                $old = $this->sent[$score] ?? null;
                if ($old !== null && $old !== $text) {
                    try {
                        $this->hostCall("scoreboard.remove_score", [
                            "objective" => self::OBJECTIVE,
                            "entry" => $old,
                        ]);
                    } catch (\Throwable) {
                    }
                }
                $this->hostCall("scoreboard.set_score", [
                    "objective" => self::OBJECTIVE,
                    "entry" => $text,
                    "score" => $score,
                ]);
                $this->sent[$score] = $text;
            }
            $liveScores = array_keys($entries);
            foreach (array_diff(array_keys($this->sent), $liveScores) as $dead) {
                try {
                    $this->hostCall("scoreboard.remove_score", [
                        "objective" => self::OBJECTIVE,
                        "entry" => $this->sent[$dead],
                    ]);
                } catch (\Throwable) {
                }
                unset($this->sent[$dead]);
            }
        } catch (\Throwable) {
        }
    }

    private function resolve(): array {
        $v = [
            "online" => "?", "max" => "?", "motd" => "?", "version" => "?",
            "tps" => "?", "mspt" => "?", "tick" => "?", "world_time" => "?",
            "weather" => "?", "time" => date("H:i:s"),
            "date" => date("Y-m-d"), "datetime" => date("Y-m-d H:i:s"),
        ];
        try {
            $v["online"] = (string)count($this->hostCall("players.list"));
        } catch (\Throwable) {
        }
        try {
            $info = $this->serverInfo();
            foreach (["max_players" => "max", "motd" => "motd", "version" => "version"] as $key => $tag) {
                $val = $info[$key] ?? null;
                if ($val !== null) {
                    $v[$tag] = (string)$val;
                }
            }
            foreach (["tps" => "tps", "mspt" => "mspt", "tick" => "tick"] as $key => $tag) {
                $val = $info[$key] ?? null;
                if ($val !== null) {
                    $v[$tag] = is_float($val) ? number_format($val, 2) : (string)$val;
                }
            }
        } catch (\Throwable) {
        }
        try {
            $time = $this->hostCall("world.get_time");
            $tod = $time["time_of_day"] ?? null;
            if ($tod !== null) {
                $v["world_time"] = $this->formatDayTime((int)$tod);
            }
            if (isset($time["tick"])) {
                $v["tick"] = (string)$time["tick"];
            }
        } catch (\Throwable) {
        }
        try {
            $weather = $this->hostCall("world.get_weather")["weather"] ?? null;
            if ($weather !== null) {
                $v["weather"] = (string)$weather;
            }
        } catch (\Throwable) {
        }
        return $v;
    }

    private function formatDayTime(int $timeOfDay): string {
        $hours = (int)(($timeOfDay / 1000.0 + 6) % 24);
        $minutes = (int)((($timeOfDay % 1000) / 1000.0) * 60);
        return sprintf("%02d:%02d", $hours, $minutes);
    }

    private function fill(string $line, array $values): string {
        $filled = preg_replace_callback('/\{([a-z_]+)\}/', function ($m) use ($values) {
            return $values[$m[1]] ?? $m[0];
        }, $line);
        return $filled ?? $line;
    }
}

(new ScoreHud())->run();
