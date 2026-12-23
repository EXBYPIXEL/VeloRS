package main

// Lane-F broken-packet capture: full inbound sequence dump
// (order, timing vs dial/spawn, packet name, payload size, hash)
// so two server builds can be diffed packet-by-packet.
// Enable with -capture. Step "move:dx,dz" walks via PlayerAuthInput.
// Lane-19: the heavy-gap summary (HEAVY* lines, heavy.go) prints
// on every run with or without -capture; this file stays the raw
// per-packet dump + per-id aggregates.

import (
	"fmt"
	"reflect"
	"sort"
	"strconv"
	"strings"
	"time"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

var serverPool = packet.NewServerPool()

func packetName(id uint32) string {
	if fn, ok := serverPool[id]; ok {
		t := reflect.TypeOf(fn())
		if t.Kind() == reflect.Ptr {
			t = t.Elem()
		}
		return t.Name()
	}
	return "UNKNOWN"
}

func printCapture(inbound []pktEvent, start, spawnedAt time.Time) {
	fmt.Printf("CAPTURE-BEGIN inbound=%d spawnAtDialPlus=%.3fs\n",
		len(inbound), spawnedAt.Sub(start).Seconds())
	type agg struct {
		count, total, max int
		first, last       float64
	}
	aggs := map[uint32]*agg{}
	for i, ev := range inbound {
		rel := ev.at.Sub(start).Seconds()
		fmt.Printf("CAPTURE seq=%d tDial=%.3f tSpawn=%+.3f id=%d name=%s len=%d sha=%s\n",
			i, rel, ev.at.Sub(spawnedAt).Seconds(), ev.id, packetName(ev.id), ev.size, ev.hash)
		a := aggs[ev.id]
		if a == nil {
			a = &agg{first: rel}
			aggs[ev.id] = a
		}
		a.count++
		a.total += ev.size
		if ev.size > a.max {
			a.max = ev.size
		}
		a.last = rel
	}
	ids := make([]int, 0, len(aggs))
	for id := range aggs {
		ids = append(ids, int(id))
	}
	sort.Ints(ids)
	for _, id := range ids {
		a := aggs[uint32(id)]
		fmt.Printf("CAPTURE-AGG id=%d name=%s count=%d totalBytes=%d maxLen=%d firstDial=%.3f lastDial=%.3f\n",
			id, packetName(uint32(id)), a.count, a.total, a.max, a.first, a.last)
	}
	fmt.Println("CAPTURE-END")
}

// moveStep walks dx,dz blocks from the current feet position in
// 20 PlayerAuthInput steps over ~2s (keeps Y; server physics /
// correction packets are part of the capture).
func (r *stepRunner) moveStep(spec string) {
	parts := strings.Split(spec, ",")
	if len(parts) != 2 {
		r.st.stepError("bad move step %q", spec)
		return
	}
	dx, err1 := strconv.ParseFloat(strings.TrimSpace(parts[0]), 32)
	dz, err2 := strconv.ParseFloat(strings.TrimSpace(parts[1]), 32)
	if err1 != nil || err2 != nil {
		r.st.stepError("bad move step %q", spec)
		return
	}
	from := r.pos
	fmt.Printf("STEP move dx=%.1f dz=%.1f from=(%.2f,%.2f,%.2f)\n", dx, dz, from[0], from[1], from[2])
	const steps = 20
	for i := 1; i <= steps; i++ {
		f := float32(i) / steps
		r.authInput(mgl32.Vec3{from[0] + float32(dx)*f, from[1], from[2] + float32(dz)*f})
		time.Sleep(100 * time.Millisecond)
	}
	fmt.Printf("STEP move done pos=(%.2f,%.2f,%.2f)\n", r.pos[0], r.pos[1], r.pos[2])
}
