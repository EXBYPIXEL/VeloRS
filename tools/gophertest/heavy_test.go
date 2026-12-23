package main

// Offline tests for lane-19 heavy-gap analysis: synthetic inbound
// events only, no server. Numbers mirror docs/QA_JOIN.md lane G2
// (compressed run1: 0.717s/0.005s; quiet reruns: 2.67s/4.05s) so
// the verdict logic is pinned to the measured phone-shape cases.

import (
	"strings"
	"testing"
	"time"

	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

var heavyBase = time.Unix(1700000000, 0)

func ev(id uint32, atSec float64, size int) pktEvent {
	return pktEvent{id: id, at: heavyBase.Add(time.Duration(atSec * float64(time.Second))), size: size, hash: "deadbeef"}
}

// joinEvents builds a minimal join: PlayStatus login + spawn,
// PlayerList pre-spawn, PlayerSkin co-arriving with 76, chunks
// between heavies, heavies at the given dial-relative times.
func joinEvents(t76, t145, t52 float64) []pktEvent {
	return []pktEvent{
		ev(packet.IDPlayStatus, 0.5, 5), // login success
		ev(packet.IDPlayerList, 1.0, 18706),
		ev(packet.IDPlayStatus, 2.0, 5), // PLAYER_SPAWN
		ev(packet.IDLevelChunk, t76-0.5, 9000),
		ev(packet.IDAvailableCommands, t76, 95476),
		ev(93, t76, 18685), // PlayerSkin, same instant as 76
		ev(packet.IDLevelChunk, t76+0.3, 7000),
		ev(packet.IDCreativeContent, t145, 44840),
		ev(packet.IDLevelChunk, t145+0.4, 6000),
		ev(packet.IDCraftingData, t52, 136644),
	}
}

func TestHeavyCompressedGapsFailAllThresholds(t *testing.T) {
	// Lane G2 run1 shape: 76->145 = 0.717s, 145->52 = 0.005s.
	rep := analyzeHeavy(joinEvents(10, 10.717, 10.722), heavyBase, 8192)
	if rep.present != 3 || !rep.ordered {
		t.Fatalf("present=%d ordered=%v, want 3/true", rep.present, rep.ordered)
	}
	if rep.spawnSource != "playstatus2" {
		t.Fatalf("spawnSource=%q, want playstatus2", rep.spawnSource)
	}
	if rep.minFirstGap < 0.004 || rep.minFirstGap > 0.006 {
		t.Fatalf("minFirstGap=%.3f, want ~0.005", rep.minFirstGap)
	}
	joined := strings.Join(rep.lines(heavyBase, 4), "\n")
	for _, want := range []string{
		"HEAVY-GAP from=76 to=145 gap=0.717s",
		"vs2=FAIL vs3=FAIL vs4=FAIL",
		"HEAVY-GAP from=145 to=52 gap=0.005s",
		"HEAVY-SUMMARY present=3/3 ordered=true",
	} {
		if !strings.Contains(joined, want) {
			t.Fatalf("missing %q in:\n%s", want, joined)
		}
	}
}

func TestHeavyQuietGapsPass2Fail3And4(t *testing.T) {
	// Lane G2 quiet rerun shape: 2.67s then 4.05s. Legacy 2s
	// floor passes both; 3s/4s targets fail the first gap only.
	rep := analyzeHeavy(joinEvents(10, 12.67, 16.72), heavyBase, 8192)
	joined := strings.Join(rep.lines(heavyBase, 2), "\n")
	for _, want := range []string{
		"HEAVY-GAP from=76 to=145 gap=2.670s min=2.000s vs2=PASS vs3=FAIL vs4=FAIL",
		"HEAVY-GAP from=145 to=52 gap=4.050s min=2.000s vs2=PASS vs3=PASS vs4=PASS",
		// First heavy measured from PLAYER_SPAWN (t=2), not dial.
		"HEAVY-GAP from=PLAYER_SPAWN to=76 gap=8.000s",
		"tSpawn=+8.000",
	} {
		if !strings.Contains(joined, want) {
			t.Fatalf("missing %q in:\n%s", want, joined)
		}
	}
}

func TestHeavyBurstAndBetweenTraffic(t *testing.T) {
	rep := analyzeHeavy(joinEvents(10, 12.67, 16.72), heavyBase, 8192)
	first := rep.first[0]
	// burstNext1s includes 76 itself + same-instant PlayerSkin
	// + the chunk 0.3s later: 95476+18685+7000.
	if first.burstNext1sBytes != 95476+18685+7000 {
		t.Fatalf("burstNext1sBytes=%d, want %d", first.burstNext1sBytes, 95476+18685+7000)
	}
	// burstPrev1s is just the chunk at t76-0.5.
	if first.burstPrev1sBytes != 9000 {
		t.Fatalf("burstPrev1sBytes=%d, want 9000", first.burstPrev1sBytes)
	}
	second := rep.first[1]
	// Between 76 and 145: PlayerSkin + one chunk.
	if second.betweenPackets != 2 || second.betweenBytes != 18685+7000 ||
		second.betweenChunks != 1 || second.betweenChunkB != 7000 {
		t.Fatalf("between=%d/%d chunks=%d/%d, want 2/%d 1/7000",
			second.betweenPackets, second.betweenBytes,
			second.betweenChunks, second.betweenChunkB, 18685+7000)
	}
}

func TestHeavyMissingRepeatAndLarge(t *testing.T) {
	inbound := []pktEvent{
		ev(packet.IDPlayStatus, 0.5, 5),
		ev(packet.IDPlayStatus, 2.0, 5),
		ev(packet.IDAvailableCommands, 6, 95476),
		ev(packet.IDCreativeContent, 10.5, 44840),
		// CraftingData never arrives; 76 re-sent 0.2s after 145
		// (dimension-change re-burst shape).
		ev(packet.IDAvailableCommands, 10.7, 95476),
		ev(93, 11, 18685), // PlayerSkin: large, not heavy
	}
	rep := analyzeHeavy(inbound, heavyBase, 8192)
	if rep.present != 2 || rep.first[2] != nil {
		t.Fatalf("present=%d first[2]=%v, want 2/nil", rep.present, rep.first[2])
	}
	joined := strings.Join(rep.lines(heavyBase, 4), "\n")
	for _, want := range []string{
		"HEAVY id=52 name=CraftingData present=false",
		"HEAVY-REPEAT id=76",
		"gapFromPrevHeavy=0.200s prevHeavy=145",
		"HEAVY-LARGE",
		"id=93 name=PlayerSkin",
		"HEAVY-SUMMARY present=2/3 ordered=true repeats=1",
	} {
		if !strings.Contains(joined, want) {
			t.Fatalf("missing %q in:\n%s", want, joined)
		}
	}
}

func assertVerdicts(rep heavyReport, inbound []pktEvent, minGap float64) map[string]bool {
	out := map[string]bool{}
	for _, a := range rep.assertions(inbound, minGap) {
		out[a.name] = a.ok
	}
	return out
}

func TestHeavyAssertionsSpawnGapAndCompanionFloor(t *testing.T) {
	if packet.IDPlayerList != 63 || packet.IDPlayerSkin != 93 {
		t.Fatalf("PlayerList=%d PlayerSkin=%d, want 63/93",
			packet.IDPlayerList, packet.IDPlayerSkin)
	}
	// Clean 4s shape: spawn t=2, heavies 6/10.5/15, PlayerList
	// pre-spawn t=1 (5s before 76), PlayerSkin t=19 (4s after 52).
	inbound := []pktEvent{
		ev(packet.IDPlayStatus, 0.5, 5),
		ev(packet.IDPlayerList, 1.0, 18706),
		ev(packet.IDPlayStatus, 2.0, 5), // PLAYER_SPAWN
		ev(packet.IDAvailableCommands, 6, 95476),
		ev(packet.IDCreativeContent, 10.5, 44840),
		ev(packet.IDCraftingData, 15, 136644),
		ev(packet.IDPlayerSkin, 19, 18685),
	}
	rep := analyzeHeavy(inbound, heavyBase, 8192)
	for name, ok := range assertVerdicts(rep, inbound, 4) {
		if !ok {
			t.Fatalf("clean 4s shape: assert %s FAIL, want all PASS", name)
		}
	}
	// First heavy only 3s after spawn: FAIL at 4s floor, PASS at 2s.
	early := joinEvents(5, 9.5, 14)
	v := assertVerdicts(analyzeHeavy(early, heavyBase, 8192), early, 4)
	if v["heavy-76-after-PLAYER_SPAWN>=4s"] {
		t.Fatal("spawn->76 gap=3s PASS at 4s floor, want FAIL")
	}
	v = assertVerdicts(analyzeHeavy(early, heavyBase, 8192), early, 2)
	if !v["heavy-76-after-PLAYER_SPAWN>=2s"] {
		t.Fatal("spawn->76 gap=3s FAIL at 2s floor, want PASS")
	}
	// Legacy 2s runs do not assert 63/93 adjacency at all.
	for name := range v {
		if strings.HasPrefix(name, "heavy-adjacency-63") ||
			strings.HasPrefix(name, "heavy-adjacency-93") {
			t.Fatalf("companion assert %s present at minGap=2, want only >=4", name)
		}
	}
}

func TestHeavyAssertionsCompanionCoArrivalFailsAt4(t *testing.T) {
	// PlayerSkin co-arriving with 76 (measured burst shape) and
	// PlayerList far from every heavy: 93 FAILs, 63 PASSes at 4s.
	inbound := joinEvents(10, 14.5, 19)
	rep := analyzeHeavy(inbound, heavyBase, 8192)
	var skinOK, listOK *bool
	for _, a := range rep.assertions(inbound, 4) {
		switch {
		case strings.HasPrefix(a.name, "heavy-adjacency-93-"):
			skinOK = &a.ok
		case strings.HasPrefix(a.name, "heavy-adjacency-63-"):
			listOK = &a.ok
		}
	}
	if skinOK == nil || *skinOK {
		t.Fatalf("PlayerSkin co-arrival verdict=%v, want FAIL assert present", skinOK)
	}
	if listOK == nil || !*listOK {
		t.Fatalf("PlayerList verdict=%v, want PASS assert present", listOK)
	}
	// Absent companion at the 4s floor fails (unprovable, not PASS).
	noSkin := []pktEvent{
		ev(packet.IDPlayStatus, 0.5, 5),
		ev(packet.IDPlayerList, 1.0, 18706),
		ev(packet.IDPlayStatus, 2.0, 5),
		ev(packet.IDAvailableCommands, 6, 95476),
		ev(packet.IDCreativeContent, 10.5, 44840),
		ev(packet.IDCraftingData, 15, 136644),
	}
	v := assertVerdicts(analyzeHeavy(noSkin, heavyBase, 8192), noSkin, 4)
	if ok, present := v["heavy-adjacency-93>=4s"]; !present || ok {
		t.Fatalf("absent PlayerSkin verdict present=%v ok=%v, want FAIL assert", present, ok)
	}
}

func TestHeavyAssertionsRepeatAdjacency(t *testing.T) {
	base := []pktEvent{
		ev(packet.IDPlayStatus, 0.5, 5),
		ev(packet.IDPlayStatus, 2.0, 5),
		ev(packet.IDAvailableCommands, 6, 95476),
		ev(packet.IDCreativeContent, 10.5, 44840),
		ev(packet.IDCraftingData, 15, 136644),
	}
	// Repeat 76 re-burst 0.2s after 52: adjacency FAILs even
	// though every first-seen gap is >=4s.
	reburst := append(append([]pktEvent{}, base...),
		ev(packet.IDAvailableCommands, 15.2, 95476))
	v := assertVerdicts(analyzeHeavy(reburst, heavyBase, 8192), reburst, 4)
	if v["heavy-adjacent-76-seq5-after-52-seq4>=4s"] {
		t.Fatal("repeat re-burst gap=0.2s PASS, want FAIL")
	}
	// Repeat spaced >=4s, then a first-seen-order pair after a
	// repeat: 145 repeat 0.5s after the 76 repeat also FAILs.
	spaced := append(append([]pktEvent{}, base...),
		ev(packet.IDAvailableCommands, 19.5, 95476),
		ev(packet.IDCreativeContent, 20, 44840))
	v = assertVerdicts(analyzeHeavy(spaced, heavyBase, 8192), spaced, 4)
	if !v["heavy-adjacent-76-seq5-after-52-seq4>=4s"] {
		t.Fatal("repeat gap=4.5s FAIL, want PASS")
	}
	if v["heavy-adjacent-145-seq6-after-76-seq5>=4s"] {
		t.Fatal("post-repeat gap=0.5s PASS, want FAIL")
	}
	// No heavies: spawn + adjacency asserts FAIL, not vacuous PASS.
	empty := []pktEvent{ev(packet.IDPlayStatus, 0.5, 5), ev(packet.IDPlayStatus, 2, 5)}
	v = assertVerdicts(analyzeHeavy(empty, heavyBase, 8192), empty, 4)
	if v["heavy-first-after-PLAYER_SPAWN>=4s"] || v["heavy-adjacency>=4s"] {
		t.Fatalf("empty capture verdicts=%v, want spawn/adjacency FAIL", v)
	}
}

func TestHeavySpawnFallbackAndOutOfOrder(t *testing.T) {
	// No PlayStatus captured: zero point falls back to DoSpawn
	// return and says so; 145 before 76 is out of order.
	inbound := []pktEvent{
		ev(packet.IDCreativeContent, 5, 44840),
		ev(packet.IDAvailableCommands, 9, 95476),
	}
	rep := analyzeHeavy(inbound, heavyBase.Add(3*time.Second), 8192)
	if rep.spawnSource != "dospawn-fallback" {
		t.Fatalf("spawnSource=%q, want dospawn-fallback", rep.spawnSource)
	}
	if rep.ordered {
		t.Fatal("ordered=true, want false (145 seq before 76)")
	}
	joined := strings.Join(rep.lines(heavyBase, 2), "\n")
	if !strings.Contains(joined, "HEAVY-SPAWN source=dospawn-fallback") {
		t.Fatalf("missing fallback line in:\n%s", joined)
	}
}
