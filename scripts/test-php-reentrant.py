#!/usr/bin/env python3
"""Simulate the exact nested notification/response ordering on the PHP SDK pipe."""
import argparse
import json
from pathlib import Path
import subprocess

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--php", default="php")
args = parser.parse_args()
fixture = Path(__file__).resolve().parents[1] / "sdk/php/test_reentrant.php"
messages = [
    {"id": 40, "method": "lifecycle.hello", "params": {"plugin": {}}},
    {"id": 42, "method": "command.execute", "params": {"command": "reentrant", "sender": {"name": "Tester"}, "args": []}},
    {"method": "event.after", "params": {"event": "world.spawn_change", "data": {}}},
    {"id": 1, "result": {"queued": True}},  # Outer host response arrives first.
    {"id": 2, "result": {"ok": True}},      # Nested log call response.
    {"method": "lifecycle.shutdown", "params": {}},
]
wire = "".join(json.dumps({"jsonrpc": "2.0", **m}) + "\n" for m in messages)
run = subprocess.run([args.php, "-n", str(fixture)], input=wire, text=True, capture_output=True, timeout=10, check=True)
responses = [json.loads(line) for line in run.stdout.splitlines()]
assert any(r.get("id") == 42 and r.get("result", {}).get("message") == "outer-ok" for r in responses), responses
assert [r["params"]["call"] for r in responses if r.get("method") == "host.call"] == ["world.set_spawn", "log"]
print("PHP reentrant host call: PASS")
