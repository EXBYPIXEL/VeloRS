package velors

import (
	"bufio"
	"encoding/json"
	"os"
	"strings"
	"testing"
)

func TestEasyAPIHostMapping(t *testing.T) {
	oldIn, oldID, oldStdout := in, nextID, os.Stdout
	f, err := os.CreateTemp(t.TempDir(), "requests")
	if err != nil {
		t.Fatal(err)
	}
	defer func() { in = oldIn; nextID = oldID; os.Stdout = oldStdout; f.Close() }()
	os.Stdout = f
	nextID = 1
	in = bufio.NewReader(strings.NewReader("{\"id\":1,\"result\":{\"block\":\"minecraft:stone\"}}\n{\"id\":2,\"result\":{\"queued\":false,\"cancelled\":true}}\n{\"id\":3,\"result\":{\"queued\":true}}\n{\"id\":4,\"result\":{\"health\":18}}\n"))
	p := &Player{Name: "Steve", Dimension: 2}
	if p.World().GetBlock(1, 64, 3)["block"] != "minecraft:stone" {
		t.Fatal("wrong read result")
	}
	if GetWorld(0).SetSpawn(1, 64, 2)["cancelled"] != true {
		t.Fatal("lost cancellation result")
	}
	p.Inventory().SetItem(4, "minecraft:bread", 3)
	p.Health()
	if _, err = f.Seek(0, 0); err != nil {
		t.Fatal(err)
	}
	dec := json.NewDecoder(f)
	var requests []map[string]any
	for j := 0; j < 4; j++ {
		var req map[string]any
		if err = dec.Decode(&req); err != nil {
			t.Fatal(err)
		}
		requests = append(requests, req["params"].(map[string]any))
	}
	for i, want := range []string{"world.get_block", "world.set_spawn", "inventory.set_item", "player.health"} {
		if requests[i]["call"] != want {
			t.Fatalf("call %d: %v", i, requests[i])
		}
	}
	if requests[0]["args"].(map[string]any)["dimension"] != float64(2) {
		t.Fatal("wrong dimension")
	}
	if requests[2]["args"].(map[string]any)["player"] != "Steve" {
		t.Fatal("wrong player")
	}
}

func TestReentrantHostCallKeepsOuterResponse(t *testing.T) {
	oldIn, oldID, oldStdout, oldListeners, oldPending := in, nextID, os.Stdout, listeners, pending
	f, err := os.CreateTemp(t.TempDir(), "requests")
	if err != nil {
		t.Fatal(err)
	}
	defer func() {
		in = oldIn
		nextID = oldID
		os.Stdout = oldStdout
		listeners = oldListeners
		pending = oldPending
		f.Close()
	}()
	os.Stdout = f
	nextID = 1
	listeners = nil
	pending = nil
	var nested map[string]any
	OnAfter("world.spawn_change", func(e *Event) { nested = HostCall("log", map[string]any{"message": "callback"}) })
	in = bufio.NewReader(strings.NewReader("{\"method\":\"event.after\",\"params\":{\"event\":\"world.spawn_change\",\"data\":{}}}\n{\"id\":1,\"result\":{\"queued\":true}}\n{\"id\":2,\"result\":{\"ok\":true}}\n"))
	result := GetWorld(0).SetSpawn(1, 64, 2)
	if result["queued"] != true || nested["ok"] != true || len(pending) != 0 {
		t.Fatalf("outer=%v nested=%v pending=%v", result, nested, pending)
	}
}
