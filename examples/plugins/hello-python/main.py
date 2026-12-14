"""Hello plugin (Python) — copy this folder into plugins/ to enable.
velors.py is the SDK; copy it alongside main.py (see docs/PLUGINS.md)."""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)),
                                "..", "..", "..", "sdk", "python"))
from velors import Plugin, on, command  # noqa: E402


class Hello(Plugin):
    def on_enable(self):
        self.logger.info("hello-python enabled")
        greeting = self.config.get("greeting", "salam")
        self.scheduler.run_timer(
            lambda: self.broadcast(f"[hello] {greeting} az plugin!"),
            delay_ticks=20 * 60, period_ticks=20 * 60)

    @on("player.join", phase="after")
    def join(self, e):
        e.player.send_message("khosh umadi! /hello ro emtehan kon")

    @on("player.chat")
    def chat(self, e):
        if e.message.strip().lower() == "ping":
            e.player.send_message("pong! (az hello-python)")

    @on("block.break", priority="high", ignore_cancelled=True)
    def protect(self, e):
        # Demo protection: bedrock-adjacent demo rule — breaking
        # diamond ore is cancelled unless the player is op.
        if e.block == "minecraft:diamond_ore":  # demo protection zone
            e.cancelled = True
            e.player.send_message("diamond ore protected-e (hello-python)")

    @command("hello", description="Say hello from the plugin",
             params=["message:message:optional"])
    def hello(self, sender, args):
        count = self.kv_get("hellos", 0) + 1
        self.kv_set("hellos", count)
        return f"salam {sender.name}! (hello #{count})"


if __name__ == "__main__":
    Hello().run()
