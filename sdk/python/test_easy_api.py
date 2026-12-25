import unittest
from velors import Plugin, Player, Event

class FakePlugin(Plugin):
    def __init__(self):
        super().__init__()
        self.calls = []

    def host_call(self, call, **args):
        self.calls.append((call, args))
        return {"world.get_block": {"block": "minecraft:stone"},
                "world.set_spawn": {"queued": False, "cancelled": True},
                "player.health": {"health": 18.5}}.get(call, {"queued": True})

class EasyApiTest(unittest.TestCase):
    def test_host_args_and_results(self):
        plugin = FakePlugin()
        player = Player(plugin, {"name": "Steve", "dimension": 2})
        self.assertEqual(player.world.get_block(1, 64, 3)["block"], "minecraft:stone")
        self.assertTrue(plugin.get_world().set_spawn(1,64,2)["cancelled"])
        player.inventory.set_item(4, "minecraft:bread", 3)
        self.assertEqual(player.get_health(), 18.5)
        self.assertEqual(plugin.calls[0], ("world.get_block", {"x":1,"y":64,"z":3,"dimension":2}))
        self.assertEqual(plugin.calls[2], ("inventory.set_item", {"player":"Steve","slot":4,"item":"minecraft:bread","count":3}))
        event = Event(plugin,"world.spawn_change",{})
        event.cancel()
        self.assertTrue(event.is_cancelled())

class ReentrantPlugin(Plugin):
    def __init__(self):
        super().__init__()
        self.incoming = iter([
            {"method": "event.after", "params": {}},
            {"id": 1, "result": {"queued": True}},
            {"id": 2, "result": {"ok": True}},
        ])
        self.sent = []
        self.nested = None

    def _send(self, msg):
        self.sent.append(msg)

    def _read_message(self):
        return next(self.incoming, None)

    def _dispatch(self, method, params):
        self.nested = self.host_call("log", message="callback")
        return {}

class ReentrantApiTest(unittest.TestCase):
    def test_outer_response_arrives_during_nested_host_call(self):
        plugin = ReentrantPlugin()
        result = plugin.host_call("world.set_spawn", position={"x": 1, "y": 64, "z": 2})
        self.assertEqual(result, {"queued": True})
        self.assertEqual(plugin.nested, {"ok": True})
        self.assertEqual([m["id"] for m in plugin.sent], [1, 2])
        self.assertFalse(plugin._pending)

if __name__ == "__main__":
    unittest.main()
