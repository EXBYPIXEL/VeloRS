"""Showcase plugin — every Plugin API surface in one file.

Copy this folder into plugins/ (velors.py is the SDK; copy it
alongside main.py like hello-python does). In game:

  /showcase        menu form (simple) -> sidebar + bossbar
  /showcase form   custom form with a response callback
  /showcase ai     spawn: guard golem, zombie-AI pig,
                   no-AI zombie statue, follow cow
  /showcase ui     custom JSON UI screen (needs ui-pack/)
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)),
                                "..", "..", "..", "sdk", "python"))
from velors import Plugin, on, command  # noqa: E402


class Showcase(Plugin):
    def on_enable(self):
        # Register AI once; spawn many. Goals are data the
        # server tick executes — no per-tick callback here,
        # and it runs even if vanilla mob AI is turned off.
        self.ai.register("guard", base="zombie", add=[
            {"type": "guard", "priority": 1, "radius": 16},
        ], remove=["wander"])
        self.ai.register("pet", goals=[
            {"type": "follow_player", "range": 32,
             "stop_distance": 2.5},
            "look_at_player",
            {"type": "wander", "radius": 6},
        ])
        self.logger.info("showcase enabled (ai: guard, pet)")

    @on("player.join", phase="after")
    def join(self, e):
        e.player.set_sidebar("§6Showcase", [
            "§fWelcome, " + e.player.name,
            "§7/showcase §ffor the menu",
            "§7/showcase ai §ffor plugin mobs",
        ])
        e.player.send_toast("Showcase", "Try /showcase")

    @command("showcase", description="Plugin API showcase",
             params=["mode:string:optional"])
    def showcase(self, sender, args):
        mode = (args[0] if args else "").lower()
        pos = sender.position or {}
        x, y, z = pos.get("x", 0), pos.get("y", 64), pos.get("z", 0)
        if mode == "ai":
            # Composed registered profile.
            self.spawn_entity("iron_golem", (x + 2, y, z),
                              ai="guard", name="Guard")
            # Another mob's behaviour, verbatim template.
            self.spawn_entity("pig", (x + 4, y, z),
                              ai="vanilla:zombie", name="Zombie Pig")
            # No AI at all (statue; physics still applies).
            self.spawn_entity("zombie", (x - 2, y, z),
                              ai="none", name="Statue")
            # Inline goal list, no registration needed.
            self.spawn_entity("cow", (x - 4, y, z), ai="pet",
                              name="Pet Cow")
            return "spawned: guard golem, zombie pig, statue, pet cow"
        if mode == "form":
            def answered(player, values):
                if values is None:
                    player.send_message("form closed")
                else:
                    player.send_message(f"you picked: {values}")
                    player.set_sidebar("§6Your picks", [
                        f"§fName: {values[1]}",
                        f"§fPvP: {values[2]}",
                        f"§fLevel: {values[3]}",
                    ])
            sender.send_custom_form("Settings", [
                {"type": "label", "text": "Showcase settings"},
                {"type": "input", "text": "Display name",
                 "placeholder": "name", "default": sender.name},
                {"type": "toggle", "text": "PvP", "default": True},
                {"type": "slider", "text": "Level",
                 "min": 0, "max": 10, "default": 5},
                {"type": "dropdown", "text": "Kit",
                 "options": ["starter", "pro", "admin"]},
            ], on_response=answered)
            return ""
        if mode == "ui":
            # Custom JSON UI: the ui-pack/ resource pack renders
            # this; without the pack nothing extra shows.
            sender.show_custom_ui("showcase_hud",
                                  {"coins": 1250, "level": 7})
            return "custom UI sent (needs ui-pack installed)"
        # Default: simple menu + bossbar + modal confirm.
        def picked(player, index):
            if index is None:
                return
            if index == 0:
                player.send_modal(
                    "Confirm", "Spawn the plugin mobs?",
                    "Yes", "No",
                    on_response=lambda p, yes:
                        self.showcase(p, ["ai"]) if yes else None)
            elif index == 1:
                self.showcase(player, ["form"])
            else:
                player.clear_sidebar()
                self.ui.hide_bossbar("showcase")
        sender.send_form("Showcase", "Pick one:",
                         ["Plugin mobs", "Settings form",
                          "Clear UI"],
                         on_response=picked)
        self.ui.bossbar("showcase", "§6Showcase boss bar",
                        health=0.75, color="yellow",
                        players=[sender])
        return ""


if __name__ == "__main__":
    Showcase().run()
