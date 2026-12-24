<?php
declare(strict_types=1);
// Hello plugin (PHP) — copy this folder into plugins/ to enable.
// Velors.php is the SDK; copy it alongside main.php (docs/PLUGINS.md).
require __DIR__ . '/Velors.php';

use Velors\{PluginBase, On, Command, FormResponse};

final class Hello extends PluginBase {
    public function onEnable(): void {
        $this->logger->info("hello-php enabled");
        $greeting = $this->config["greeting"] ?? "salam";
        $this->scheduler->runTimer(
            fn() => $this->broadcast("[hello] $greeting az plugin!"),
            20 * 60, 20 * 60);
    }

    #[On("player.join", phase: "after")]
    public function join($e): void {
        $e->player->sendMessage("khosh umadi! /hello ro emtehan kon");
    }

    #[On("player.chat")]
    public function chat($e): void {
        if (strtolower(trim($e->message)) === "ping") {
            $e->player->sendMessage("pong! (az hello-php)");
        }
    }

    #[On("block.break", priority: "high", ignoreCancelled: true)]
    public function protect($e): void {
        if ($e->block === "minecraft:diamond_ore") { // demo protection
            $e->cancel();
            $e->player->sendMessage("diamond ore protected-e (hello-php)");
        }
    }

    #[Command("hello", description: "Say hello from the plugin",
              params: ["message:message:optional"])]
    public function hello($sender, array $args): string {
        $count = (int)$this->kvGet("hellos", 0) + 1;
        $this->kvSet("hellos", $count);
        // New read/UI API in a few lines (raw hostCall).
        try {
            $block = $this->hostCall("world.get_block",
                ["x" => 0, "y" => 64, "z" => 0])["block"] ?? "?";
        } catch (\Throwable) {
            $block = "?";
        }
        if ($sender->name !== "CONSOLE") {
            $this->simpleForm($sender->name, "Hello",
                "block@0,64,0: $block",
                ["OK", "Nice"],
                function (FormResponse $r) use ($block): void {
                    if ($r->closed) {
                        $this->logger->info("{$r->playerName} closed the hello form");
                        return;
                    }
                    $this->logger->info(
                        "{$r->playerName} picked button {$r->button} (block=$block)");
                });
        }
        return "salam {$sender->name}! (hello #$count, block=$block)";
    }
}

(new Hello())->run();
