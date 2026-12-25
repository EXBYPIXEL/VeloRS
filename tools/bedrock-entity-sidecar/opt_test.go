package main

import (
	"encoding/json"
	"testing"
)

func TestActorFlagMask(t *testing.T) {
	a := &actor{}
	// baby/sitting/timer1 + mask edges
	for _, n := range []int{11, 24, 115, 0, 63, 64, 127} {
		if a.Flag(n) {
			t.Fatalf("flag %d set before setFlag", n)
		}
		a.setFlag(n, true)
		if !a.Flag(n) {
			t.Fatalf("flag %d not set", n)
		}
		a.setFlag(n, false)
		if a.Flag(n) {
			t.Fatalf("flag %d not cleared", n)
		}
	}
	if a.flagExtra != nil {
		t.Fatal("overflow map allocated for in-mask flags")
	}
	// Outside the mask: overflow map keeps old semantics.
	a.setFlag(200, true)
	if !a.Flag(200) || a.Flag(201) || a.Flag(-1) {
		t.Fatal("overflow flag semantics broken")
	}
	a.setFlag(200, false)
	if a.Flag(200) {
		t.Fatal("overflow flag not cleared")
	}
}

func TestTickReplyKeyOrder(t *testing.T) {
	b, err := json.Marshal(tickReply{Decisions: []Decision{{ID: 1}},
		Type: "decisions", V: 2})
	if err != nil {
		t.Fatal(err)
	}
	want := `{"decisions":[{"id":1,"target":0}],"type":"decisions","v":2}`
	if string(b) != want {
		t.Fatalf("got %s want %s", b, want)
	}
}

func BenchmarkHandleTick(b *testing.B) {
	kinds := []struct{ kind, cat string }{
		{"minecraft:zombie", "hostile"}, {"minecraft:cow", "passive"},
		{"minecraft:skeleton", "hostile"}, {"minecraft:pig", "passive"},
	}
	req := Request{Type: "tick", Day: true, Difficulty: 2,
		Players: []PlayerIn{{ID: 1, Health: 20}}}
	for i := 0; i < 200; i++ {
		k := kinds[i%len(kinds)]
		req.Mobs = append(req.Mobs, MobIn{
			ID: int64(1000 + i), Kind: k.kind, Category: k.cat,
			Behavior: "walk", X: float64(i%20) * 3, Y: 64,
			Z: float64(i/20) * 6, Health: 20, MaxHealth: 20,
			Width: 0.6, Height: 1.95, Speed: 2.3, Follow: 35,
			OnGround: true,
		})
	}
	var buf []Decision
	req.Tick = 1
	buf = handleTick(req, buf) // build goal sets outside the timer
	b.ReportAllocs()
	b.ResetTimer()
	for i := 0; i < b.N; i++ {
		req.Tick = uint64(i + 2)
		buf = handleTick(req, buf)
	}
}
