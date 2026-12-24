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
        # New read/UI API in a few lines (raw host_call; typed
        # SDK wrappers are a follow-up). Guarded: get_block
        # needs server snapshot/callback data.
        try:
            block = self.host_call(
                "world.get_block", x=0, y=64, z=0).get("block", "?")
        except Exception:
            block = "?"
        if sender.name != "CONSOLE":
            self.simple_form(sender, "Hello", f"block@0,64,0: {block}",
                             ["OK", "Nice"],
                             callback=self._hello_form_answer)
        return f"salam {sender.name}! (hello #{count}, block={block})"

    def _hello_form_answer(self, r):
        if r.closed:
            self.logger.info(f"{r.player_name} closed the hello form")
            return
        self.logger.info(
            f"{r.player_name} picked button {r.button} "
            f"on form {r.form_id}")


if __name__ == "__main__":
    Hello().run()
