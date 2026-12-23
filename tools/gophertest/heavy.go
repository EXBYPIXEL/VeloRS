package main

// Lane-19 heavy-gap capture analysis (docs/BROKEN_PACKET.md).
//
// Why this exists: the old harness only asserted first-seen
// AvailableCommands(76) -> CreativeContent(145) -> CraftingData(52)
// gaps >= 2s, buried in ASSERT lines. That hid the actual
// black-screen metric three ways:
//
//  1. Threshold drift: HeavyGate is designed for >= 4s after the
//     previous heavy packet was actually sent, QA target is
//     >= 3-4s client-observed, but the assert floor was 2s — so a
//     2.67s first gap (lane G2 reruns) printed PASS while failing
//     the design target. Every gap now reports verdicts vs 2/3/4s
//     side by side, and -heavy-min-gap raises the assert floor
//     (use 4 for a HeavyGate proof run; default stays 2 so legacy
//     scenario runs do not silently change meaning).
//  2. Wrong zero point: gaps were only relative to dial/DoSpawn
//     return. PLAYER_SPAWN is the second inbound PlayStatus
//     (login success, then spawn — see skin.go); heavy timing is
//     now also reported against that packet's arrival, which is
//     what the gate is keyed on server-side.
//  3. Invisible burst context: PlayerSkin (93, ~18.7 KB) arrives
//     in the same instant as AvailableCommands, and chunk backlog
//     between heavies is what compresses client-observed gaps
//     under load. Each heavy now reports packets/bytes/chunks
//     since the previous heavy, bytes arriving in the 1s before
//     and after it (co-arrival burst), and every large packet
//     (>= -heavy-large-bytes, default 8192: StartGame, PlayerList,
//     BiomeDefinitionList, PlayerSkin, ...) is inventoried.
//     Repeat sends of a heavy id (dimension change, respawn
//     re-sync) are listed too, with the gap from the previous
//     heavy occurrence of any id — first-seen alone cannot see a
//     re-burst.
//  4. Unasserted edges: PLAYER_SPAWN -> first heavy, repeat
//     re-bursts and the large companions PlayerList(63) /
//     PlayerSkin(93) co-arriving with a heavy were only printed.
//     heavyReport.assertions now asserts spawn->first heavy and
//     every adjacent heavy-occurrence pair (repeats included)
//     >= -heavy-min-gap, and — at the 4s HeavyGate floor
//     (-heavy-min-gap >= 4) — every 63/93 occurrence >= floor
//     from its nearest heavy occurrence. Absent packets fail:
//     adjacency that cannot be proven is not a PASS.
//
// All analysis is pure over the recorder's inbound events, so it
// is unit-tested offline (heavy_test.go) and identical for
// -capture, default and graphical runs. Lines are stable
// key=value (HEAVY / HEAVY-GAP / HEAVY-LARGE / HEAVY-SUMMARY) so
// two builds can be diffed with grep, no CAPTURE dump required.

import (
	"fmt"
	"math"
	"time"

	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// heavyThresholds are the verdict yardsticks printed for every
// gap: 2s legacy assert floor, 3s QA minimum, 4s HeavyGate design.
var heavyThresholds = []float64{2, 3, 4}

type heavyOccurrence struct {
	seq  int // index into inbound
	id   uint32
	at   time.Time
	size int
	hash string
	// Gap from the previous heavy occurrence (any heavy id);
	// -1 for the first heavy occurrence overall.
	gapFromPrevHeavy float64
	prevHeavyID      uint32
	// Traffic strictly between the previous heavy occurrence and
	// this one: distinguishes "gate sent too soon" (little
	// between) from "backlog flushed back-to-back" (many chunk
	// bytes queued between, gap still compressed).
	betweenPackets int
	betweenBytes   int
	betweenChunks  int
	betweenChunkB  int
	// Co-arrival burst: inbound bytes in [at-1s, at) and
	// [at, at+1s) (the latter includes this packet). Catches
	// same-instant companions like PlayerSkin with 76.
	burstPrev1sBytes int
	burstNext1sBytes int
}

type heavyReport struct {
	// PLAYER_SPAWN arrival (2nd PlayStatus) and where it came
	// from: "playstatus2" or "dospawn-fallback".
	spawnAt     time.Time
	spawnSource string
	// First occurrence per heavyJoin id, in heavyJoin order;
	// nil entry = never arrived.
	first []*heavyOccurrence
	// Every heavy occurrence in arrival order (repeats incl.).
	all []heavyOccurrence
	// Every inbound packet >= largeBytes, in arrival order.
	large []heavyOccurrence
	// Smallest first-seen inter-heavy gap; -1 if < 2 present.
	minFirstGap float64
	present     int
	ordered     bool // first-seen seq strictly increasing
}

func analyzeHeavy(inbound []pktEvent, spawnedAt time.Time, largeBytes int) heavyReport {
	rep := heavyReport{spawnAt: spawnedAt, spawnSource: "dospawn-fallback", minFirstGap: -1, ordered: true}
	playStatus := 0
	for _, ev := range inbound {
		if ev.id == packet.IDPlayStatus {
			playStatus++
			if playStatus == 2 {
				rep.spawnAt, rep.spawnSource = ev.at, "playstatus2"
				break
			}
		}
	}
	isHeavy := map[uint32]bool{}
	for _, id := range heavyJoin {
		isHeavy[id] = true
	}
	firstIdx := map[uint32]int{} // heavy id -> index into rep.all
	var prev *heavyOccurrence
	for i, ev := range inbound {
		if ev.size >= largeBytes {
			rep.large = append(rep.large, heavyOccurrence{seq: i, id: ev.id, at: ev.at, size: ev.size, hash: ev.hash})
		}
		if !isHeavy[ev.id] {
			continue
		}
		occ := heavyOccurrence{seq: i, id: ev.id, at: ev.at, size: ev.size, hash: ev.hash, gapFromPrevHeavy: -1}
		if prev != nil {
			occ.gapFromPrevHeavy = ev.at.Sub(prev.at).Seconds()
			occ.prevHeavyID = prev.id
			for _, between := range inbound[prev.seq+1 : i] {
				occ.betweenPackets++
				occ.betweenBytes += between.size
				if between.id == packet.IDLevelChunk {
					occ.betweenChunks++
					occ.betweenChunkB += between.size
				}
			}
		}
		for _, other := range inbound {
			d := other.at.Sub(ev.at)
			switch {
			case d >= -time.Second && d < 0:
				occ.burstPrev1sBytes += other.size
			case d >= 0 && d < time.Second:
				occ.burstNext1sBytes += other.size
			}
		}
		rep.all = append(rep.all, occ)
		if _, seen := firstIdx[ev.id]; !seen {
			firstIdx[ev.id] = len(rep.all) - 1
		}
		prev = &rep.all[len(rep.all)-1]
	}
	prevSeq := -1
	var prevFirst *heavyOccurrence
	for _, id := range heavyJoin {
		idx, ok := firstIdx[id]
		if !ok {
			rep.first = append(rep.first, nil)
			continue
		}
		occ := &rep.all[idx]
		rep.first = append(rep.first, occ)
		rep.present++
		if occ.seq <= prevSeq {
			rep.ordered = false
		}
		prevSeq = occ.seq
		if prevFirst != nil {
			gap := occ.at.Sub(prevFirst.at).Seconds()
			if rep.minFirstGap < 0 || gap < rep.minFirstGap {
				rep.minFirstGap = gap
			}
		}
		prevFirst = occ
	}
	return rep
}

// gapVerdicts renders PASS/FAIL of one gap vs each threshold,
// e.g. "vs2=PASS vs3=FAIL vs4=FAIL". Negative gap = out of order.
func gapVerdicts(gap float64) string {
	out := ""
	for _, th := range heavyThresholds {
		v := "FAIL"
		if gap >= th {
			v = "PASS"
		}
		out += fmt.Sprintf(" vs%g=%s", th, v)
	}
	return out
}

// lines renders the stable HEAVY* summary. start is dial time.
func (rep heavyReport) lines(start time.Time, minGap float64) []string {
	var out []string
	out = append(out, fmt.Sprintf(
		"HEAVY-SPAWN source=%s tDial=%.3f (zero point for tSpawn below; dospawn-fallback means no 2nd PlayStatus was captured)",
		rep.spawnSource, rep.spawnAt.Sub(start).Seconds()))
	var prevFirst *heavyOccurrence
	for i, id := range heavyJoin {
		occ := rep.first[i]
		if occ == nil {
			out = append(out, fmt.Sprintf("HEAVY id=%d name=%s present=false", id, packetName(id)))
			continue
		}
		out = append(out, fmt.Sprintf(
			"HEAVY id=%d name=%s seq=%d tDial=%.3f tSpawn=%+.3f len=%d sha=%s burstPrev1sBytes=%d burstNext1sBytes=%d",
			id, packetName(id), occ.seq, occ.at.Sub(start).Seconds(),
			occ.at.Sub(rep.spawnAt).Seconds(), occ.size, occ.hash,
			occ.burstPrev1sBytes, occ.burstNext1sBytes))
		if prevFirst != nil {
			gap := occ.at.Sub(prevFirst.at).Seconds()
			out = append(out, fmt.Sprintf(
				"HEAVY-GAP from=%d to=%d gap=%.3fs min=%.3fs%s betweenPackets=%d betweenBytes=%d betweenChunks=%d betweenChunkBytes=%d",
				prevFirst.id, id, gap, minGap, gapVerdicts(gap),
				occ.betweenPackets, occ.betweenBytes, occ.betweenChunks, occ.betweenChunkB))
		} else {
			// First heavy vs PLAYER_SPAWN: asserted >= minGap by
			// heavyReport.assertions (HeavyGate wants >= 4s).
			gap := occ.at.Sub(rep.spawnAt).Seconds()
			out = append(out, fmt.Sprintf(
				"HEAVY-GAP from=PLAYER_SPAWN to=%d gap=%.3fs min=%.3fs%s",
				id, gap, minGap, gapVerdicts(gap)))
		}
		prevFirst = occ
	}
	// Repeat heavy sends beyond the first-seen set.
	firstSeqs := map[int]bool{}
	for _, occ := range rep.first {
		if occ != nil {
			firstSeqs[occ.seq] = true
		}
	}
	for _, occ := range rep.all {
		if firstSeqs[occ.seq] {
			continue
		}
		out = append(out, fmt.Sprintf(
			"HEAVY-REPEAT id=%d name=%s seq=%d tDial=%.3f tSpawn=%+.3f len=%d gapFromPrevHeavy=%.3fs prevHeavy=%d%s betweenPackets=%d betweenBytes=%d betweenChunks=%d",
			occ.id, packetName(occ.id), occ.seq, occ.at.Sub(start).Seconds(),
			occ.at.Sub(rep.spawnAt).Seconds(), occ.size,
			occ.gapFromPrevHeavy, occ.prevHeavyID, gapVerdicts(occ.gapFromPrevHeavy),
			occ.betweenPackets, occ.betweenBytes, occ.betweenChunks))
	}
	for _, occ := range rep.large {
		out = append(out, fmt.Sprintf(
			"HEAVY-LARGE seq=%d id=%d name=%s tDial=%.3f tSpawn=%+.3f len=%d sha=%s",
			occ.seq, occ.id, packetName(occ.id), occ.at.Sub(start).Seconds(),
			occ.at.Sub(rep.spawnAt).Seconds(), occ.size, occ.hash))
	}
	summary := fmt.Sprintf("HEAVY-SUMMARY present=%d/%d ordered=%v repeats=%d large=%d",
		rep.present, len(heavyJoin), rep.ordered, len(rep.all)-rep.present, len(rep.large))
	if rep.minFirstGap >= 0 {
		summary += fmt.Sprintf(" minFirstGap=%.3fs min=%.3fs%s", rep.minFirstGap, minGap, gapVerdicts(rep.minFirstGap))
	} else {
		summary += " minFirstGap=n/a (fewer than 2 heavy packets arrived)"
	}
	out = append(out, summary)
	return out
}

// heavyCompanionIDs are the large non-heavy join packets that must
// not co-arrive with a heavy packet at the 4s HeavyGate floor:
// PlayerList(63, own-skin entry, ~18.7 KB) and PlayerSkin(93,
// post-spawn skin refresh, ~18.7 KB).
var heavyCompanionIDs = []uint32{packet.IDPlayerList, packet.IDPlayerSkin}

// assertions returns the heavy-timing assertions beyond the
// first-seen present/order/gap checks in main.go:
//
//   - spawn -> first heavy occurrence >= minGap;
//   - adjacency: every consecutive pair of heavy occurrences
//     (first-seen and repeats alike, so a dimension-change /
//     respawn re-burst cannot hide behind first-seen gaps)
//     >= minGap;
//   - companions: only when minGap >= 4 (the HeavyGate proof
//     floor; run.sh passes -heavy-min-gap 4), every PlayerList(63)
//     / PlayerSkin(93) occurrence >= minGap from its nearest
//     heavy occurrence, before or after it.
//
// Missing packets fail rather than passing vacuously: a gap that
// cannot be proven from the capture is not evidence of stagger.
func (rep heavyReport) assertions(inbound []pktEvent, minGap float64) []assertion {
	var out []assertion
	add := func(name string, ok bool, detail string) {
		out = append(out, assertion{name, ok, detail})
	}

	// PLAYER_SPAWN -> first heavy occurrence (chronological).
	if len(rep.all) == 0 {
		add(fmt.Sprintf("heavy-first-after-PLAYER_SPAWN>=%gs", minGap), false,
			"no heavy packet arrived, spawn gap unprovable")
	} else {
		first := rep.all[0]
		gap := first.at.Sub(rep.spawnAt).Seconds()
		add(fmt.Sprintf("heavy-%d-after-PLAYER_SPAWN>=%gs", first.id, minGap),
			gap >= minGap,
			fmt.Sprintf("gap=%.3fs%s spawnSource=%s seq=%d",
				gap, gapVerdicts(gap), rep.spawnSource, first.seq))
	}

	// Adjacent heavy occurrences, repeats included.
	if len(rep.all) < 2 {
		add(fmt.Sprintf("heavy-adjacency>=%gs", minGap), false,
			fmt.Sprintf("heavyOccurrences=%d, adjacency unprovable", len(rep.all)))
	}
	firstSeqs := map[int]bool{}
	for _, occ := range rep.first {
		if occ != nil {
			firstSeqs[occ.seq] = true
		}
	}
	for i := 1; i < len(rep.all); i++ {
		prev, occ := rep.all[i-1], rep.all[i]
		gap := occ.at.Sub(prev.at).Seconds()
		add(fmt.Sprintf("heavy-adjacent-%d-seq%d-after-%d-seq%d>=%gs",
			occ.id, occ.seq, prev.id, prev.seq, minGap),
			gap >= minGap,
			fmt.Sprintf("gap=%.3fs%s repeat=%v betweenBytes=%d betweenChunks=%d",
				gap, gapVerdicts(gap), !firstSeqs[occ.seq],
				occ.betweenBytes, occ.betweenChunks))
	}

	// PlayerList(63)/PlayerSkin(93) adjacency to heavies, 4s floor.
	if minGap >= 4 {
		for _, id := range heavyCompanionIDs {
			seen := 0
			for seq, ev := range inbound {
				if ev.id != id {
					continue
				}
				seen++
				name := fmt.Sprintf("heavy-adjacency-%d-seq%d>=%gs", id, seq, minGap)
				if len(rep.all) == 0 {
					add(name, false, "no heavy packet arrived, adjacency unprovable")
					continue
				}
				var nearest heavyOccurrence
				nearestAbs := math.Inf(1)
				for _, occ := range rep.all {
					if d := math.Abs(ev.at.Sub(occ.at).Seconds()); d < nearestAbs {
						nearest, nearestAbs = occ, d
					}
				}
				add(name, nearestAbs >= minGap,
					fmt.Sprintf("%s nearestHeavy=%d seq=%d delta=%+.3fs absGap=%.3fs%s len=%d",
						packetName(id), nearest.id, nearest.seq,
						ev.at.Sub(nearest.at).Seconds(), nearestAbs,
						gapVerdicts(nearestAbs), ev.size))
			}
			if seen == 0 {
				add(fmt.Sprintf("heavy-adjacency-%d>=%gs", id, minGap), false,
					fmt.Sprintf("%s never arrived, adjacency unprovable", packetName(id)))
			}
		}
	}
	return out
}

func printHeavyReport(inbound []pktEvent, start, spawnedAt time.Time, minGap float64, largeBytes int) heavyReport {
	rep := analyzeHeavy(inbound, spawnedAt, largeBytes)
	for _, line := range rep.lines(start, minGap) {
		fmt.Println(line)
	}
	return rep
}
