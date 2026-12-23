package main

// GopherTest: joins with gophertunnel (protocol 766), strictly
// decodes every packet the server sends, and FAILS (non-zero exit)
// on decode errors, read errors, unknown packets, or failed
// assertions. It used to print "DONE OK" and exit 0 no matter what
// (docs/gaps-070/testing-builds.md G1/G2); that is fixed here.
//
// Usage: gophertest [flags] [addr] [seconds] [step...]
//
//	addr     default 127.0.0.1:19132
//	seconds  read window after spawn, default 20. The staggered
//	         join sends CraftingData at PLAYER_SPAWN+12s, so runs
//	         shorter than 16s are raised to 16s unless
//	         -allow-short is given (a short run may never decode
//	         the largest packet and still look green).
//	step     "/command ..."        CommandRequest (0.4s apart)
//	         "chat:text"           chat message
//	         "sleep:N"             wait N seconds
//	         "break:x,y,z"         UseItem break-block transaction
//	         "interact:x,y,z[,f]"  UseItem click-block (open chest...)
//	         "close-container"     ContainerClose for last opened window
//	         "authinput:x,y,z"     one PlayerAuthInput (feet coords)
//	         "fall:height"         auth-input descent of height blocks
//	                               from the current (top) position
//	         "attack-nearest:type[:hits]"  melee nearest actor of type
//	         "attack-last:type[:hits]"     melee last-added actor of
//	                                       type, /tp-chasing it into range
//
// Flags: -name, -uuid (identity, for two-client tests), -scenario
// full, -expect-ids 76,145,... / -forbid-ids (extra packet-id
// assertions), -allow-short, -allow-decode-errors, -no-assert
// (probe mode: still fails on decode/read errors unless allowed),
// -capture (full inbound dump), -heavy-min-gap seconds (heavy-gap
// assert floor, default 2; use 4 for a HeavyGate proof run),
// -heavy-large-bytes (large-packet inventory threshold).
//
// Every run prints HEAVY/HEAVY-GAP/HEAVY-LARGE/HEAVY-SUMMARY lines
// (heavy.go): first-seen heavy timing vs PLAYER_SPAWN (2nd
// PlayStatus), each inter-heavy gap with PASS/FAIL vs 2/3/4s,
// packets/bytes/chunks between heavies, 1s co-arrival burst bytes,
// repeat heavy sends, and every large packet. Grep HEAVY to diff
// two builds' join bursts without the full -capture dump.
//
// Default assertions: spawn, >=9 LevelChunks, heavy join packets
// AvailableCommands(76) -> CreativeContent(145) -> CraftingData(52)
// all present, in that order, >= -heavy-min-gap apart, PLAYER_SPAWN
// -> first heavy >= -heavy-min-gap, every adjacent heavy occurrence
// (repeats included) >= -heavy-min-gap, and at -heavy-min-gap >= 4
// every PlayerList(63)/PlayerSkin(93) >= that floor from its nearest
// heavy (staggered join / black-screen regression; heavy.go
// assertions), own PlayerList skin entry present
// (072-skin: it belongs in the pre-spawn burst, not the stagger;
// -scenario skin asserts that timing strictly), zero decode errors,
// zero unknown packets, chat echo for chat: steps, a successful
// CommandOutput for /command steps (and /list must name the player).
//
// -scenario full additionally drives chest open/close, mob death
// (summon pig + melee) and fall damage (tp up + auth-input descent)
// and asserts ContainerOpen at the placed chest, CraftingData with
// recipes, pig death/removal + loot, and SetHealth dropping below
// 20 after the fall. It needs the player in ops.txt (setblock /
// summon / tp / gamemode are operator commands) and survival
// gamemode; run it against a throwaway world/data-dir. Crafting
// itself is asserted at the CraftingData level (decoded, recipes
// > 0); a full ItemStackRequest craft transaction is not driven
// yet. Exit codes: 2 dial, 3 spawn, 4 decode/read/unknown,
// 5 assertion failure, 0 only when everything passed.

import (
	"context"
	"crypto/sha256"
	"flag"
	"fmt"
	"log/slog"
	"math"
	"net"
	"os"
	"regexp"
	"sort"
	"strconv"
	"strings"
	"sync"
	"time"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/login"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Heavy staggered-join packet IDs (see tick_join_packets in server.rs).
var heavyJoin = []uint32{
	packet.IDAvailableCommands, // 76, spawn+3s
	packet.IDCreativeContent,   // 145, spawn+6s
	// PlayerList (63) is NOT a staggered heavy packet (072-skin):
	// the own-skin entry must arrive pre-spawn, before
	// PLAYER_SPAWN, like PocketMine/old Python. See skin.go.
	packet.IDCraftingData, // 52, spawn+9s
}

// errCounter is an slog.Handler that counts error-level records
// (gophertunnel logs "read packet: ..." there on decode failure and
// then silently skips the packet) while still writing them to stderr.
type errState struct {
	mu    sync.Mutex
	count int
	msgs  []string
}

type errCounter struct {
	state  *errState
	inner  slog.Handler
	attrs  []slog.Attr
	groups []string
}

func (e *errCounter) Enabled(ctx context.Context, l slog.Level) bool {
	return e.inner.Enabled(ctx, l)
}

func (e *errCounter) Handle(ctx context.Context, r slog.Record) error {
	if r.Level >= slog.LevelError {
		e.state.mu.Lock()
		e.state.count++
		if len(e.state.msgs) < 20 {
			e.state.msgs = append(e.state.msgs, r.Message)
		}
		e.state.mu.Unlock()
	}
	return e.inner.Handle(ctx, r)
}

func (e *errCounter) WithAttrs(attrs []slog.Attr) slog.Handler {
	return &errCounter{state: e.state, inner: e.inner.WithAttrs(attrs), attrs: attrs}
}

func (e *errCounter) WithGroup(name string) slog.Handler {
	return &errCounter{state: e.state, inner: e.inner.WithGroup(name), groups: []string{name}}
}

func (e *errCounter) snapshot() (int, []string) {
	e.state.mu.Lock()
	defer e.state.mu.Unlock()
	return e.state.count, append([]string(nil), e.state.msgs...)
}

type pktEvent struct {
	id   uint32
	at   time.Time
	size int
	hash string
	src  string
}

// recorder collects PacketFunc events. Direction is resolved
// retroactively once the remote address is known (inbound ==
// src == RemoteAddr), so dialing "localhost:19132" instead of
// "127.0.0.1:19132" no longer silently counts nothing (G5).
type recorder struct {
	mu     sync.Mutex
	start  time.Time
	remote string
	events []pktEvent
}

func (r *recorder) record(header packet.Header, payload []byte, src, dst net.Addr) {
	sum := sha256.Sum256(payload)
	r.mu.Lock()
	r.events = append(r.events, pktEvent{
		id:   header.PacketID,
		at:   time.Now(),
		size: len(payload),
		hash: fmt.Sprintf("%x", sum[:4]),
		src:  src.String(),
	})
	r.mu.Unlock()
}

func (r *recorder) setRemote(addr net.Addr) {
	r.mu.Lock()
	r.remote = addr.String()
	r.mu.Unlock()
}

// inbound returns only server->client events, in arrival order.
func (r *recorder) inbound() []pktEvent {
	r.mu.Lock()
	defer r.mu.Unlock()
	var out []pktEvent
	for _, ev := range r.events {
		if ev.src == r.remote {
			out = append(out, ev)
		}
	}
	return out
}

type containerOpen struct {
	windowID byte
	typ      byte
	pos      protocol.BlockPos
	entityID int64
}

type stackResp struct {
	id         int32
	status     byte
	containers int
	detail     string
}

// state is everything the read loop observed, for assertions.
type state struct {
	mu               sync.Mutex
	actorType        map[uint64]string
	lastActorByType  map[string]uint64
	deadIDs          map[uint64]bool
	actorPos         map[uint64]mgl32.Vec3
	removedTypes     map[string]int
	deathEvents      map[string]int
	addItems         int
	chats            []string
	cmdOutputs       []string
	cmdSuccess       int
	containerOpens   []containerOpen
	lastContainer    *containerOpen
	craftingRecipes  int // -1 until CraftingData decoded
	creativeItems    int
	availableCmds    int
	playerListNames  []string
	skinObs          []skinObs // 072-skin decoded PlayerList/PlayerSkin skins
	health           []int32
	unknownIDs       map[uint32]int
	disconnect       string
	readErr          error
	stepErrs         []string
	fallStartedAt    time.Time
	fallBaseline     int32 // health when mark-fall ran (20 if unseen)
	healthAfterFall  []int32
	pigSummonedItems int // AddItemActor count when pig step started
	// phase2 observations
	updateBlocks []blockUpdate
	setTimes     []int32
	trades       []tradeOpen
	blockEvents  int
	levelChunks  int
	marks        map[string]mark
	actorSeen    map[string]int
	// crafting scenario observations
	itemNames   map[int32]string
	invContents map[uint32][]protocol.ItemInstance // window<<8|container
	slotItems   map[string]protocol.ItemInstance   // window/container/slot
	responses   []stackResp
	recipeByOut map[string]uint32
	craftChecks []assertion
	// death-respawn scenario observations (072-respawn)
	respawns     []respawnObs
	movePlayers  []movePlayerObs
	abilitiesAt  []time.Time
	publisherAt  []time.Time
	invContentAt []time.Time
	attributesAt []time.Time
	healthAt     []healthObs
	respawnMark  time.Time // when client-ready was sent
	gfx          *gfxState // graphical headless client (graphical.go)
	// wave2 graphical matrix observations (graphical2.go)
	contByWindow   map[uint32][]protocol.ItemInstance // last InventoryContent per window
	contKindWindow map[uint32]byte                    // container id of that content
	setData        []setDataObs                       // ContainerSetData (furnace/brewing bars)
	enchantOpts    []enchantObs                       // PlayerEnchantOptions
	mobEffects     []string                           // MobEffect packets, formatted
	addPlayers     []string                           // AddPlayer usernames (multiplayer)
	multiRecipes   []uint32                           // CraftingData multi-recipe ids
}

type setDataObs struct {
	window byte
	key    int32
	value  int32
	at     time.Time
}

type enchantObs struct {
	options int
	detail  string
	at      time.Time
}

type respawnObs struct {
	state byte
	pos   mgl32.Vec3
	at    time.Time
}

type movePlayerObs struct {
	pos  mgl32.Vec3
	mode byte
	at   time.Time
	id   uint64 // entity runtime id (self vs other players)
}

type healthObs struct {
	health int32
	at     time.Time
}

type blockUpdate struct {
	pos     protocol.BlockPos
	runtime uint32
	at      time.Time
}

type tradeOpen struct {
	window byte
	size   int32
	name   string
	offers int // serialised offer bytes
	at     time.Time
}

// mark is a snapshot taken by a "mark:<label>" step, so assertions
// can compare before/after (lamp runtime ID, trade count, chunks).
type mark struct {
	lastRuntime map[protocol.BlockPos]uint32
	trades      int
	setTimes    int
	chats       int
	levelChunks int
	villagers   int
}

func newState() *state {
	return &state{
		actorType:       map[uint64]string{},
		lastActorByType: map[string]uint64{},
		deadIDs:         map[uint64]bool{},
		actorPos:        map[uint64]mgl32.Vec3{},
		removedTypes:    map[string]int{},
		deathEvents:     map[string]int{},
		craftingRecipes: -1,
		unknownIDs:      map[uint32]int{},
		marks:           map[string]mark{},
		actorSeen:       map[string]int{},
		itemNames:       map[int32]string{},
		invContents:     map[uint32][]protocol.ItemInstance{},
		slotItems:       map[string]protocol.ItemInstance{},
		recipeByOut:     map[string]uint32{},
		gfx:             newGfxState(),
		contByWindow:    map[uint32][]protocol.ItemInstance{},
		contKindWindow:  map[uint32]byte{},
	}
}

func (s *state) stepError(format string, args ...any) {
	msg := fmt.Sprintf(format, args...)
	fmt.Println("STEP ERROR:", msg)
	s.mu.Lock()
	s.stepErrs = append(s.stepErrs, msg)
	s.mu.Unlock()
}

type assertion struct {
	name   string
	ok     bool
	detail string
}

func parseIDs(csv string) ([]uint32, error) {
	if strings.TrimSpace(csv) == "" {
		return nil, nil
	}
	var out []uint32
	for _, part := range strings.Split(csv, ",") {
		v, err := strconv.ParseUint(strings.TrimSpace(part), 0, 32)
		if err != nil {
			return nil, fmt.Errorf("bad packet id %q: %w", part, err)
		}
		out = append(out, uint32(v))
	}
	return out, nil
}

func main() {
	fs := flag.NewFlagSet("gophertest", flag.ExitOnError)
	name := fs.String("name", "GopherTest", "player display name")
	uuid := fs.String("uuid", "11111111-2222-3333-4444-555555555555", "player identity UUID")
	scenario := fs.String("scenario", "", "scripted scenario: full|phase2|crafting|death-respawn|skin|graphical")
	gfxOut := fs.String("gfx-out", "", "graphical client output dir (PNG snapshots + report); enables capture with any scenario")
	gfxRegistry := fs.String("gfx-registry", "", "path to data/block_registry.txt (default: auto-detect)")
	gfxPack := fs.String("gfx-resource-pack", "", "local vanilla resource_pack dir for textures (default: auto-detect bedrock-samples; local only, never redistributed)")
	gfxOnly := fs.String("gfx-only", "", "graphical stages to run, comma list: survival,chest,containers,crafting,furnace,enchant,creative,mob,species,redstone,village,structures,dimension,portal,tnt,respawn,multiplayer,tps (default all; join always runs)")
	gfxMatrixFlag := fs.Bool("gfx-matrix", false, "print scenario matrix + coverage, write MATRIX.md/matrix.json, exit")
	skinMode := fs.String("skin-mode", "custom", "skin scenario login skin: custom|invalid|transparent")
	expectCSV := fs.String("expect-ids", "", "comma-separated inbound packet IDs that must arrive")
	forbidCSV := fs.String("forbid-ids", "", "comma-separated inbound packet IDs that must not arrive")
	allowShort := fs.Bool("allow-short", false, "allow a read window under 16s (may miss CraftingData)")
	allowDecode := fs.Bool("allow-decode-errors", false, "do not fail on packet decode errors")
	noAssert := fs.Bool("no-assert", false, "probe mode: skip gameplay assertions")
	capture := fs.Bool("capture", false, "dump full inbound packet sequence (name/order/size/timing) for build diffing")
	heavyMinGap := fs.Float64("heavy-min-gap", 2, "assert floor seconds: PLAYER_SPAWN->first heavy, adjacent heavy occurrences incl. repeats, first-seen 76->145->52; at >=4 also PlayerList(63)/PlayerSkin(93) adjacency to heavies (2=legacy, 4=HeavyGate design proof)")
	heavyLargeBytes := fs.Int("heavy-large-bytes", 8192, "HEAVY-LARGE inventory threshold bytes (StartGame/PlayerList/PlayerSkin/...)")
	dialTimeout := fs.Float64("dial-timeout", 20, "dial timeout seconds (raise under parallel-lane CPU load)")
	spawnTimeout := fs.Float64("spawn-timeout", 30, "DoSpawn timeout seconds")
	_ = fs.Parse(os.Args[1:])
	if *gfxMatrixFlag {
		dir := *gfxOut
		if dir == "" {
			dir = "../graphical-client"
			if _, err := os.Stat("tools/graphical-client"); err == nil {
				dir = "tools/graphical-client"
			}
		}
		printGfxMatrix(dir)
		return
	}
	args := fs.Args()

	addr := "127.0.0.1:19132"
	seconds := 20.0
	secondsSet := false
	if len(args) > 0 {
		addr = args[0]
		args = args[1:]
	}
	if len(args) > 0 {
		if v, err := strconv.ParseFloat(args[0], 64); err == nil {
			seconds = v
			secondsSet = true
			args = args[1:]
		}
	}
	steps := args
	if *scenario != "" && *scenario != "full" && *scenario != "phase2" && *scenario != "crafting" && *scenario != "death-respawn" && *scenario != "skin" && *scenario != "graphical" {
		fmt.Println("unknown -scenario:", *scenario)
		os.Exit(2)
	}
	if *scenario == "full" && !secondsSet {
		seconds = 48
	}
	if *scenario == "phase2" && !secondsSet {
		seconds = 125
	}
	if *scenario == "crafting" && !secondsSet {
		seconds = 75
	}
	if *scenario == "death-respawn" && !secondsSet {
		seconds = 34
	}
	if *scenario == "skin" && !secondsSet {
		seconds = 20
	}
	if *scenario == "graphical" && !secondsSet {
		seconds = 1500 // BH-lane20: 600s cap truncated stages after redstone under parallel-lane CPU load (render 38s); scenario signals done, read loop exits early
	}
	if seconds < 16 && !*allowShort {
		fmt.Printf("NOTE: raising read window %.1fs -> 16s (CraftingData lands at spawn+12s; -allow-short to override)\n", seconds)
		seconds = 16
	}
	expectIDs, err := parseIDs(*expectCSV)
	if err != nil {
		fmt.Println(err)
		os.Exit(2)
	}
	forbidIDs, err := parseIDs(*forbidCSV)
	if err != nil {
		fmt.Println(err)
		os.Exit(2)
	}
	if *heavyMinGap < 0 || *heavyLargeBytes <= 0 {
		fmt.Println("bad -heavy-min-gap / -heavy-large-bytes:", *heavyMinGap, *heavyLargeBytes)
		os.Exit(2)
	}

	captureMode = *capture
	errs := &errCounter{state: &errState{}, inner: slog.NewTextHandler(os.Stderr, nil)}
	rec := &recorder{start: time.Now()}
	st := newState()
	if *scenario == "graphical" || *gfxOut != "" {
		st.gfx.configure(*gfxOut, *gfxRegistry, *gfxPack, *gfxOnly)
	}
	d := minecraft.Dialer{
		ErrorLog:     slog.New(errs),
		IdentityData: login.IdentityData{DisplayName: *name, Identity: *uuid},
		PacketFunc: func(header packet.Header, payload []byte, src, dst net.Addr) {
			rec.record(header, payload, src, dst)
			gfxRawPacket(st, header, payload, src, dst)
		},
	}
	var sent *sentSkin
	if *scenario == "skin" || *scenario == "graphical" {
		d.ClientData, sent = makeSkinClientData(*skinMode)
		fmt.Printf("skin scenario mode=%s sent id=%q pixels=%dB sha=%s cape=%dB\n",
			sent.mode, sent.skinID, len(sent.pixels), hashPrefix(sent.pixels), len(sent.cape))
	}
	fmt.Println("dialing", addr)
	conn, err := d.DialTimeout("raknet", addr, time.Duration(*dialTimeout*float64(time.Second)))
	if err != nil {
		fmt.Println("DIAL ERROR:", err)
		os.Exit(2)
	}
	rec.setRemote(conn.RemoteAddr())
	spawnEye := conn.GameData().PlayerPosition
	feet := mgl32.Vec3{spawnEye[0], spawnEye[1] - 1.621, spawnEye[2]}
	fmt.Println("dial ok, game data:", conn.GameData().WorldName,
		"spawn(eye)", spawnEye, "feet", feet)
	if err := conn.DoSpawnTimeout(time.Duration(*spawnTimeout * float64(time.Second))); err != nil {
		fmt.Println("DOSPAWN ERROR:", err)
		os.Exit(3)
	}
	for _, e := range conn.GameData().Items {
		st.itemNames[int32(e.RuntimeID)] = e.Name
	}
	spawnedAt := time.Now()
	fmt.Println("SPAWNED OK")
	st.gfx.mu.Lock()
	st.gfx.playerPos = feet
	st.gfx.playerYaw = conn.GameData().Yaw
	st.gfx.playerPitch = conn.GameData().Pitch
	st.gfx.dimension = conn.GameData().Dimension
	st.gfx.gamemode = conn.GameData().PlayerGameMode
	st.gfx.mu.Unlock()

	if *scenario == "full" {
		steps = scenarioSteps(*name, feet)
	} else if *scenario == "phase2" {
		steps = phase2Steps(*name, feet)
	} else if *scenario == "crafting" {
		steps = []string{"crafting-scenario"}
	} else if *scenario == "skin" {
		steps = []string{"chat:hello from gophertunnel", "/list"}
	} else if *scenario == "graphical" {
		steps = []string{"graphical-scenario"}
	} else if *scenario == "death-respawn" {
		steps = []string{"sleep:13", "/gamemode survival",
			"/give @s diamond 1", "sleep:0.6", "death-respawn",
			"sleep:2", "chat:respawn-alive", "/list"}
	} else if len(steps) == 0 {
		steps = []string{"chat:hello from gophertunnel", "/list"}
	}

	runner := &stepRunner{conn: conn, st: st, name: *name, pos: feet, selfID: conn.GameData().EntityRuntimeID, reqID: -1000, addr: addr}
	go runner.run(steps)

	deadline := spawnedAt.Add(time.Duration(seconds * float64(time.Second)))
	moveCount := map[uint64]int{}
	for time.Now().Before(deadline) {
		if *scenario == "graphical" {
			select {
			case <-st.gfx.done:
				// Let trailing packets (TPS output, respawn sync) land.
				time.Sleep(800 * time.Millisecond)
				goto readDone
			default:
			}
		}
		_ = conn.SetReadDeadline(time.Now().Add(2 * time.Second))
		pk, err := conn.ReadPacket()
		if err != nil {
			if strings.Contains(err.Error(), "deadline") {
				continue
			}
			fmt.Println("READ ERROR:", err)
			st.mu.Lock()
			st.readErr = err
			st.mu.Unlock()
			break
		}
		observe(st, pk, moveCount)
	}
readDone:
	_ = conn.Close()

	// ---- report + assertions ----
	inbound := rec.inbound()
	counts := map[uint32]int{}
	firstSeen := map[uint32]pktEvent{}
	var order []uint32
	for _, ev := range inbound {
		if counts[ev.id] == 0 {
			order = append(order, ev.id)
			firstSeen[ev.id] = ev
		}
		counts[ev.id]++
	}
	ids := make([]int, 0, len(counts))
	for id := range counts {
		ids = append(ids, int(id))
	}
	sort.Ints(ids)
	fmt.Println("packet counts (inbound):")
	for _, id := range ids {
		ev := firstSeen[uint32(id)]
		fmt.Printf("  id=%d count=%d first=t+%.2fs len=%d sha=%s\n",
			id, counts[uint32(id)], ev.at.Sub(rec.start).Seconds(), ev.size, ev.hash)
	}
	fmt.Println("first-seen order:", order)
	if *capture {
		printCapture(inbound, rec.start, spawnedAt)
	}
	// Heavy-gap summary on every run (not just -capture): this is
	// the black-screen metric, see heavy.go / docs/BROKEN_PACKET.md.
	heavyRep := printHeavyReport(inbound, rec.start, spawnedAt, *heavyMinGap, *heavyLargeBytes)

	decodeErrs, decodeMsgs := errs.snapshot()
	st.mu.Lock()
	fmt.Printf("chats=%d cmdOutputs=%d cmdSuccess=%d containerOpens=%d craftingRecipes=%d creativeItems=%d availableCmds=%d health=%v unknown=%v decodeErrors=%d\n",
		len(st.chats), len(st.cmdOutputs), st.cmdSuccess, len(st.containerOpens),
		st.craftingRecipes, st.creativeItems, st.availableCmds, st.health,
		st.unknownIDs, decodeErrs)
	readErr := st.readErr
	unknown := st.unknownIDs
	st.mu.Unlock()
	for _, m := range decodeMsgs {
		fmt.Println("DECODE ERROR:", m)
	}

	var asserts []assertion
	add := func(name string, ok bool, detail string) {
		asserts = append(asserts, assertion{name, ok, detail})
	}
	if !*noAssert {
		add("spawn", true, "DoSpawn succeeded")
		add("level-chunks>=9", counts[packet.IDLevelChunk] >= 9,
			fmt.Sprintf("LevelChunk count=%d", counts[packet.IDLevelChunk]))
		// Staggered heavy join: present, ordered, >= -heavy-min-gap
		// apart (default 2s legacy floor; HEAVY-GAP lines always
		// show vs2/vs3/vs4 so a 2.67s gap cannot read as a plain
		// PASS against the 3-4s design target).
		var prevHeavy *heavyOccurrence
		for i, id := range heavyJoin {
			occ := heavyRep.first[i]
			if occ == nil {
				add(fmt.Sprintf("heavy-%d-present", id), false, "never arrived")
				continue
			}
			add(fmt.Sprintf("heavy-%d-present", id), true,
				fmt.Sprintf("seq=%d first=tDial+%.2fs tSpawn=%+.2fs len=%d",
					occ.seq, occ.at.Sub(rec.start).Seconds(),
					occ.at.Sub(heavyRep.spawnAt).Seconds(), occ.size))
			if prevHeavy != nil {
				gap := occ.at.Sub(prevHeavy.at).Seconds()
				add(fmt.Sprintf("heavy-%d-after-%d>=%gs", id, prevHeavy.id, *heavyMinGap),
					gap >= *heavyMinGap,
					fmt.Sprintf("gap=%.3fs%s betweenBytes=%d betweenChunks=%d",
						gap, gapVerdicts(gap), occ.betweenBytes, occ.betweenChunks))
			}
			prevHeavy = occ
		}
		add("heavy-order-76-145-52", heavyRep.present == len(heavyJoin) && heavyRep.ordered,
			fmt.Sprintf("present=%d/%d ordered=%v", heavyRep.present, len(heavyJoin), heavyRep.ordered))
		// Spawn->first heavy, repeat adjacency, and (at the 4s
		// floor) PlayerList(63)/PlayerSkin(93) adjacency to heavies.
		for _, a := range heavyRep.assertions(inbound, *heavyMinGap) {
			add(a.name, a.ok, a.detail)
		}
		// Chat / command steps must be answered.
		for _, step := range steps {
			if strings.HasPrefix(step, "chat:") {
				msg := strings.TrimPrefix(step, "chat:")
				st.mu.Lock()
				found := false
				for _, c := range st.chats {
					if strings.Contains(c, msg) {
						found = true
					}
				}
				st.mu.Unlock()
				add("chat-echo:"+msg, found, "Text packet containing the message")
			}
		}
		hasCmd, hasList := false, false
		for _, step := range steps {
			if strings.HasPrefix(step, "/") {
				hasCmd = true
				if step == "/list" || strings.HasPrefix(step, "/list ") {
					hasList = true
				}
			}
		}
		if hasCmd {
			st.mu.Lock()
			add("command-output-success", st.cmdSuccess >= 1,
				fmt.Sprintf("successful CommandOutputs=%d of %d", st.cmdSuccess, len(st.cmdOutputs)))
			if hasList {
				found := false
				for _, o := range st.cmdOutputs {
					if strings.Contains(o, *name) {
						found = true
					}
				}
				add("list-names-player", found, "/list output contains "+*name)
			}
			st.mu.Unlock()
		}
		if *scenario == "full" {
			assertScenario(st, feet, add)
		}
		if *scenario == "phase2" {
			assertPhase2(st, feet, add)
		}
		if *scenario == "crafting" {
			assertCrafting(st, add)
		}
		if *scenario == "death-respawn" {
			assertDeathRespawn(st, add)
		}
		if *scenario == "skin" {
			assertSkin(st, inbound, rec.start, *name, *uuid, sent, add)
		}
		if *scenario == "graphical" {
			assertGraphical(st, add)
		}
	}
	for _, id := range expectIDs {
		add(fmt.Sprintf("expect-id-%d", id), counts[id] > 0, fmt.Sprintf("count=%d", counts[id]))
	}
	for _, id := range forbidIDs {
		add(fmt.Sprintf("forbid-id-%d", id), counts[id] == 0, fmt.Sprintf("count=%d", counts[id]))
	}
	st.mu.Lock()
	for _, e := range st.stepErrs {
		add("step", false, e)
	}
	st.mu.Unlock()

	if st.gfx.enabled {
		writeGfxReport(st, asserts, counts)
	}
	failed := 0
	for _, a := range asserts {
		status := "PASS"
		if !a.ok {
			status = "FAIL"
			failed++
		}
		fmt.Printf("ASSERT %s %s (%s)\n", status, a.name, a.detail)
	}
	if readErr != nil {
		fmt.Println("DONE FAIL: read error:", readErr)
		os.Exit(4)
	}
	if len(unknown) > 0 {
		fmt.Println("DONE FAIL: unknown packets:", unknown)
		os.Exit(4)
	}
	if decodeErrs > 0 && !*allowDecode {
		fmt.Printf("DONE FAIL: %d decode error(s)\n", decodeErrs)
		os.Exit(4)
	}
	if failed > 0 {
		fmt.Printf("DONE FAIL: %d assertion(s) failed\n", failed)
		os.Exit(5)
	}
	fmt.Println("DONE OK")
}

// scenarioSteps builds the full gameplay scenario around the spawn
// position. Needs ops.txt entry + survival; see header comment.
func scenarioSteps(name string, feet mgl32.Vec3) []string {
	bx := int(math.Floor(float64(feet[0])))
	by := int(math.Floor(float64(feet[1])))
	bz := int(math.Floor(float64(feet[2])))
	chest := fmt.Sprintf("%d,%d,%d", bx+1, by, bz)
	return []string{
		"sleep:13", // past CraftingData at spawn+12s
		"chat:hello from gophertunnel",
		"/list",
		"/gamemode survival",
		// Chest: place, open (ContainerOpen at that pos), close.
		fmt.Sprintf("/setblock %d %d %d chest", bx+1, by, bz),
		"sleep:1",
		"interact:" + chest,
		"sleep:1.5",
		"close-container",
		"sleep:0.5",
		// Mob death: summon a pig next to spawn, melee it down.
		fmt.Sprintf("/summon pig %d %d %d", bx+1, by, bz+1),
		"sleep:1.5",
		"attack-last:minecraft:pig:25",
		"sleep:3", // death event / corpse removal / loot
		// Fall: mark baseline health first (server gravity may
		// land the player during the sleep after /tp, before the
		// auth-input descent even starts), teleport 10 up, then
		// auth-input descent to the ground.
		"mark-fall",
		fmt.Sprintf("/tp %s %d %d %d", name, bx, by+10, bz),
		// Let server gravity land the player (no auth-input:
		// scripted descent fought movement correction and the
		// landing never registered as a fall).
		"sleep:4",
	}
}

func assertScenario(st *state, feet mgl32.Vec3, add func(string, bool, string)) {
	bx := int32(math.Floor(float64(feet[0])))
	by := int32(math.Floor(float64(feet[1])))
	bz := int32(math.Floor(float64(feet[2])))
	st.mu.Lock()
	defer st.mu.Unlock()
	chestOK := false
	for _, o := range st.containerOpens {
		if o.pos == (protocol.BlockPos{bx + 1, by, bz}) {
			chestOK = true
		}
	}
	add("chest-container-open", chestOK,
		fmt.Sprintf("ContainerOpens=%v want pos [%d %d %d]", st.containerOpens, bx+1, by, bz))
	add("craft-data-recipes", st.craftingRecipes > 0,
		fmt.Sprintf("CraftingData recipes=%d (full craft transaction not driven yet)", st.craftingRecipes))
	add("creative-content-items", st.creativeItems > 0,
		fmt.Sprintf("CreativeContent items=%d", st.creativeItems))
	dead := st.deathEvents["minecraft:pig"] > 0 || st.removedTypes["minecraft:pig"] > 0
	add("mob-death-pig", dead,
		fmt.Sprintf("deathEvents=%v removed=%v", st.deathEvents, st.removedTypes))
	add("mob-loot-pig", st.addItems > st.pigSummonedItems,
		fmt.Sprintf("AddItemActor total=%d at-summon=%d", st.addItems, st.pigSummonedItems))
	minHealth := st.fallBaseline
	for _, h := range st.healthAfterFall {
		if h < minHealth {
			minHealth = h
		}
	}
	// 10-block fall = 7 damage vanilla; allow slack for regen
	// ticks landing between SetHealth packets.
	add("fall-damage", minHealth <= st.fallBaseline-5,
		fmt.Sprintf("baseline=%d SetHealth after fall=%v min=%d (10-block fall should deal 7)",
			st.fallBaseline, st.healthAfterFall, minHealth))
}

var locateRe = regexp.MustCompile(`nearest minecraft:(\w+) is at \[(-?\d+), (-?\d+), (-?\d+)\] \((\d+) blocks away\)`)

// tpToLocate parses the last /locate output and teleports there
// (2 blocks above the reported origin, gravity lands the player).
func (r *stepRunner) tpToLocate() {
	// /locate can take seconds (structure scan); poll for its
	// output instead of assuming it beat the step sleep.
	var outs []string
	for i := 0; i < 50; i++ {
		r.st.mu.Lock()
		outs = append([]string(nil), r.st.cmdOutputs...)
		r.st.mu.Unlock()
		found := false
		for _, o := range outs {
			if locateRe.MatchString(o) {
				found = true
			}
		}
		if found {
			break
		}
		time.Sleep(500 * time.Millisecond)
	}
	for i := len(outs) - 1; i >= 0; i-- {
		m := locateRe.FindStringSubmatch(outs[i])
		if m == nil {
			continue
		}
		x, _ := strconv.Atoi(m[2])
		y, _ := strconv.Atoi(m[3])
		z, _ := strconv.Atoi(m[4])
		fmt.Printf("STEP tp-to-locate %s [%d %d %d] dist=%s\n", m[1], x, y, z, m[5])
		r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, x, y+2, z))
		r.pos = mgl32.Vec3{float32(x) + 0.5, float32(y + 2), float32(z) + 0.5}
		return
	}
	r.st.stepError("tp-to-locate: no locate output seen in %v", outs)
}

func (r *stepRunner) cmd(line string) {
	fmt.Println("STEP cmd:", line)
	_ = r.conn.WritePacket(&packet.CommandRequest{
		CommandLine: line,
		CommandOrigin: protocol.CommandOrigin{
			Origin:    protocol.CommandOriginPlayer,
			UUID:      [16]byte{1, 2, 3},
			RequestID: "helper",
		},
	})
	time.Sleep(400 * time.Millisecond)
}

// interactEntity right-clicks the last-added actor of a type
// (villager trade UI), /tp-chasing next to it first.
func (r *stepRunner) interactEntity(typ string) {
	r.st.mu.Lock()
	tradesBefore := len(r.st.trades)
	r.st.mu.Unlock()
	for attempt := 0; attempt < 3; attempt++ {
		r.st.mu.Lock()
		target := r.st.lastActorByType[typ]
		pos := r.st.actorPos[target]
		r.st.mu.Unlock()
		if target == 0 {
			r.st.stepError("interact-entity: no %s seen", typ)
			return
		}
		tx := int(math.Floor(float64(pos[0]))) + 1
		ty := int(math.Floor(float64(pos[1])))
		tz := int(math.Floor(float64(pos[2])))
		r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, tx, ty, tz))
		r.pos = mgl32.Vec3{float32(tx) + 0.5, float32(ty), float32(tz) + 0.5}
		time.Sleep(600 * time.Millisecond)
		fmt.Printf("STEP interact-entity %s id=%d attempt=%d\n", typ, target, attempt)
		_ = r.conn.WritePacket(&packet.InventoryTransaction{
			TransactionData: &protocol.UseItemOnEntityTransactionData{
				TargetEntityRuntimeID: target,
				ActionType:            protocol.UseItemOnEntityActionInteract,
				HotBarSlot:            0,
				Position:              mgl32.Vec3{r.pos[0], r.pos[1] + 1.621, r.pos[2]},
			},
		})
		time.Sleep(1200 * time.Millisecond)
		r.st.mu.Lock()
		got := len(r.st.trades)
		r.st.mu.Unlock()
		if got > tradesBefore {
			return
		}
	}
}

// phase2Steps: adversarial overnight QA — join/chat, chest,
// lever->wire->lamp on AND off, pig death, summoned-villager trade
// (composter job site) + wandering trader, bed sleep at night,
// /locate village + teleport there, gravity fall. Needs op +
// survival + throwaway world, like full.
func phase2Steps(name string, feet mgl32.Vec3) []string {
	bx := int(math.Floor(float64(feet[0])))
	by := int(math.Floor(float64(feet[1])))
	bz := int(math.Floor(float64(feet[2])))
	sb := func(x, y, z int, block string) string {
		return fmt.Sprintf("/setblock %d %d %d %s", x, y, z, block)
	}
	steps := []string{
		"sleep:13",
		"chat:hello from gophertunnel",
		"/list",
		"/gamemode survival",
		"/time set day",
		// Chest.
		sb(bx+1, by, bz, "chest"),
		"sleep:1",
		fmt.Sprintf("interact:%d,%d,%d", bx+1, by, bz),
		"sleep:1.5",
		"close-container",
		"sleep:0.5",
		// Lever -> wire -> lamp on a stone platform at by+2/by+3.
		sb(bx+2, by+2, bz, "stone"),
		sb(bx+3, by+2, bz, "stone"),
		sb(bx+4, by+2, bz, "stone"),
		sb(bx+4, by+3, bz, "redstone_lamp"),
		sb(bx+3, by+3, bz, "redstone_wire"),
		sb(bx+2, by+3, bz, "lever"),
		"sleep:1.5",
		"mark:lever-off0",
		fmt.Sprintf("interact:%d,%d,%d", bx+2, by+3, bz),
		"sleep:1.5",
		"mark:lever-on",
		fmt.Sprintf("interact:%d,%d,%d", bx+2, by+3, bz),
		"sleep:1.5",
		"mark:lever-off1",
		// Mob death.
		fmt.Sprintf("/summon pig %d %d %d", bx+1, by, bz+1),
		"sleep:1.5",
		"attack-last:minecraft:pig:25",
		"sleep:3",
		fmt.Sprintf("/tp %s %d %d %d", name, bx, by, bz),
		"sleep:1",
		// Trade: composter job site, then summon villager; give
		// the POI scan time to claim farmer profession.
		sb(bx-2, by, bz, "composter"),
		fmt.Sprintf("/summon villager %d %d %d", bx-1, by, bz+1),
		"sleep:8",
		"mark:trade-villager-before",
		"interact-entity:minecraft:villager",
		"sleep:1.5",
		"mark:trade-villager-after",
		// Wandering trader (always tradeable in vanilla).
		fmt.Sprintf("/summon wandering_trader %d %d %d", bx+2, by, bz+2),
		"sleep:2",
		"mark:trade-trader-before",
		"interact-entity:minecraft:wandering_trader",
		"sleep:1.5",
		"mark:trade-trader-after",
		// Sleep: bed at night must skip to morning.
		sb(bx, by-1, bz+1, "stone"),
		sb(bx, by-1, bz+2, "stone"),
		sb(bx, by, bz+2, "bed"),
		fmt.Sprintf("/tp %s %d %d %d", name, bx, by, bz+1),
		"sleep:0.5",
		"/time set night",
		"sleep:0.5",
		"mark:sleep-before",
		fmt.Sprintf("interact:%d,%d,%d", bx, by, bz+2),
		"sleep:7",
		"/time query daytime",
		"sleep:1",
		"mark:sleep-after",
		"/time set day",
		// Village locate + teleport.
		"/locate structure village",
		"sleep:1.5",
		"mark:village-before",
		"tp-to-locate",
		"sleep:7",
		"mark:village-after",
		// Gravity fall back at spawn.
		sb(bx, by-1, bz, "stone"),
		sb(bx, by, bz, "air"),
		sb(bx, by+1, bz, "air"),
		fmt.Sprintf("/tp %s %d %d %d", name, bx, by, bz),
		"sleep:1.5",
		"mark-fall",
		fmt.Sprintf("/tp %s %d %d %d", name, bx, by+10, bz),
		"sleep:4",
	}
	return steps
}

func assertPhase2(st *state, feet mgl32.Vec3, add func(string, bool, string)) {
	bx := int32(math.Floor(float64(feet[0])))
	by := int32(math.Floor(float64(feet[1])))
	bz := int32(math.Floor(float64(feet[2])))
	st.mu.Lock()
	defer st.mu.Unlock()
	chestOK := false
	for _, o := range st.containerOpens {
		if o.pos == (protocol.BlockPos{bx + 1, by, bz}) {
			chestOK = true
		}
	}
	add("chest-container-open", chestOK,
		fmt.Sprintf("ContainerOpens=%v want pos [%d %d %d]", st.containerOpens, bx+1, by, bz))
	add("craft-data-recipes", st.craftingRecipes > 0,
		fmt.Sprintf("CraftingData recipes=%d", st.craftingRecipes))
	add("creative-content-items", st.creativeItems > 0,
		fmt.Sprintf("CreativeContent items=%d", st.creativeItems))
	// Lever/wire/lamp runtime IDs at the three marks.
	lamp := protocol.BlockPos{bx + 4, by + 3, bz}
	wire := protocol.BlockPos{bx + 3, by + 3, bz}
	off0, on, off1 := st.marks["lever-off0"], st.marks["lever-on"], st.marks["lever-off1"]
	add("lever-lamp-on", on.lastRuntime[lamp] != 0 && on.lastRuntime[lamp] != off0.lastRuntime[lamp],
		fmt.Sprintf("lamp runtime off0=%d on=%d", off0.lastRuntime[lamp], on.lastRuntime[lamp]))
	add("lever-wire-powered", on.lastRuntime[wire] != off0.lastRuntime[wire],
		fmt.Sprintf("wire runtime off0=%d on=%d", off0.lastRuntime[wire], on.lastRuntime[wire]))
	add("lever-lamp-off-again", off1.lastRuntime[lamp] == off0.lastRuntime[lamp] && off0.lastRuntime[lamp] != 0,
		fmt.Sprintf("lamp runtime off0=%d on=%d off1=%d", off0.lastRuntime[lamp], on.lastRuntime[lamp], off1.lastRuntime[lamp]))
	// Pig death + loot.
	dead := st.deathEvents["minecraft:pig"] > 0 || st.removedTypes["minecraft:pig"] > 0
	add("mob-death-pig", dead,
		fmt.Sprintf("deathEvents=%v removed=%v", st.deathEvents, st.removedTypes))
	add("mob-loot-pig", st.addItems > st.pigSummonedItems,
		fmt.Sprintf("AddItemActor total=%d at-summon=%d", st.addItems, st.pigSummonedItems))
	// Trades.
	tvb, tva := st.marks["trade-villager-before"], st.marks["trade-villager-after"]
	vilTrade := tva.trades > tvb.trades
	detail := fmt.Sprintf("UpdateTrade before=%d after=%d all=%v chats=%v", tvb.trades, tva.trades, st.trades, st.chats)
	if vilTrade && len(st.trades) > tvb.trades {
		t := st.trades[tvb.trades]
		vilTrade = t.size > 0 && t.offers > 0
		detail += fmt.Sprintf(" firstVillagerTrade size=%d name=%q offersBytes=%d", t.size, t.name, t.offers)
	}
	add("trade-summoned-villager", vilTrade, detail)
	ttb, tta := st.marks["trade-trader-before"], st.marks["trade-trader-after"]
	add("trade-wandering-trader", tta.trades > ttb.trades,
		fmt.Sprintf("UpdateTrade before=%d after=%d all=%v", ttb.trades, tta.trades, st.trades))
	// Sleep.
	sleepText := false
	for _, c := range st.chats {
		if strings.Contains(c, "Sleeping") || strings.Contains(c, "Good morning") {
			sleepText = true
		}
	}
	timeAfter := -1
	for _, o := range st.cmdOutputs {
		if m := regexp.MustCompile(`The time is (\d+)`).FindStringSubmatch(o); m != nil {
			timeAfter, _ = strconv.Atoi(m[1])
		}
	}
	add("sleep-bed-text", sleepText, fmt.Sprintf("chats=%v", st.chats))
	add("sleep-night-skipped", timeAfter >= 0 && timeAfter < 6000,
		fmt.Sprintf("time query after bed=%d setTimes=%v (night was 13000)", timeAfter, st.setTimes))
	// Village.
	locateOK, locateDetail := false, "no locate output"
	for _, o := range st.cmdOutputs {
		if m := locateRe.FindStringSubmatch(o); m != nil && m[1] == "village" {
			locateOK = true
			locateDetail = o
		}
	}
	add("locate-village", locateOK, locateDetail)
	vb, va := st.marks["village-before"], st.marks["village-after"]
	add("village-teleport-chunks", va.levelChunks-vb.levelChunks >= 9,
		fmt.Sprintf("LevelChunks before=%d after=%d", vb.levelChunks, va.levelChunks))
	add("village-villagers-seen", va.villagers > vb.villagers,
		fmt.Sprintf("villager AddActor before=%d after=%d actorSeen=%v", vb.villagers, va.villagers, st.actorSeen))
	// Fall.
	minHealth := st.fallBaseline
	for _, h := range st.healthAfterFall {
		if h < minHealth {
			minHealth = h
		}
	}
	add("fall-damage", minHealth <= st.fallBaseline-5,
		fmt.Sprintf("baseline=%d SetHealth after fall=%v min=%d (10-block fall should deal 7)",
			st.fallBaseline, st.healthAfterFall, minHealth))
}

// observe records one decoded packet into state and prints the
// interesting ones (same spirit as the original harness).
func observe(st *state, pk packet.Packet, moveCount map[uint64]int) {
	st.mu.Lock()
	defer st.mu.Unlock()
	observeGfx(st, pk)
	switch p := pk.(type) {
	case *packet.Unknown:
		st.unknownIDs[p.PacketID]++
		fmt.Printf("UNKNOWN id=%d len=%d\n", p.PacketID, len(p.Payload))
	case *packet.Text:
		st.chats = append(st.chats, p.Message)
		fmt.Printf("TEXT type=%d src=%q msg=%q\n", p.TextType, p.SourceName, p.Message)
	case *packet.CommandOutput:
		var msgs []string
		for _, m := range p.OutputMessages {
			msgs = append(msgs, m.Message)
		}
		st.cmdOutputs = append(st.cmdOutputs, strings.Join(msgs, " "))
		if p.SuccessCount >= 1 {
			st.cmdSuccess++
		}
		fmt.Printf("CMDOUT success=%d msgs=%v\n", p.SuccessCount, msgs)
	case *packet.AvailableCommands:
		auditAvailableCommands(p)
		st.availableCmds = len(p.Commands)
		fmt.Printf("AVAILABLECOMMANDS commands=%d enums=%d\n", len(p.Commands), len(p.EnumValues))
	case *packet.CreativeContent:
		st.creativeItems = len(p.Items)
		fmt.Printf("CREATIVECONTENT items=%d\n", len(p.Items))
	case *packet.PlayerList:
		for _, e := range p.Entries {
			st.playerListNames = append(st.playerListNames, e.Username)
		}
		fmt.Printf("PLAYERLIST action=%d entries=%d names=%v\n", p.ActionType, len(p.Entries), st.playerListNames)
		observeSkin(st, pk)
	case *packet.PlayerSkin:
		observeSkin(st, pk)
	case *packet.CraftingData:
		auditCraftingData(st, p)
		st.craftingRecipes = len(p.Recipes)
		for _, r := range p.Recipes {
			var out []protocol.ItemStack
			var netID uint32
			if mr, ok := r.(*protocol.MultiRecipe); ok {
				st.multiRecipes = append(st.multiRecipes, mr.RecipeNetworkID)
				continue
			}
			switch rec := r.(type) {
			case *protocol.ShapelessRecipe:
				out, netID = rec.Output, rec.RecipeNetworkID
				if rec.Block != "crafting_table" {
					continue
				}
			case *protocol.ShapedRecipe:
				out, netID = rec.Output, rec.RecipeNetworkID
				if rec.Block != "crafting_table" {
					continue
				}
			default:
				continue
			}
			if len(out) > 0 {
				if name := st.itemNames[out[0].NetworkID]; name != "" {
					if _, ok := st.recipeByOut[name]; !ok {
						st.recipeByOut[name] = netID
					}
				}
			}
		}
		fmt.Printf("CRAFTINGDATA recipes=%d potion=%d planksRecipe=%d stickRecipe=%d\n",
			len(p.Recipes), len(p.PotionRecipes),
			st.recipeByOut["minecraft:oak_planks"], st.recipeByOut["minecraft:stick"])
	case *packet.ContainerOpen:
		o := containerOpen{windowID: p.WindowID, typ: p.ContainerType, pos: p.ContainerPosition, entityID: p.ContainerEntityUniqueID}
		st.containerOpens = append(st.containerOpens, o)
		st.lastContainer = &o
		fmt.Printf("CONTAINEROPEN window=%d type=%d pos=%v entity=%d\n", p.WindowID, p.ContainerType, p.ContainerPosition, p.ContainerEntityUniqueID)
	case *packet.InventoryContent:
		st.invContentAt = append(st.invContentAt, time.Now())
		st.invContents[p.WindowID<<8|uint32(p.Container.ContainerID)] =
			append([]protocol.ItemInstance(nil), p.Content...)
		if len(p.Content) > 1 {
			// Multi-slot content = the container grid itself
			// (single-slot contents are station sub-containers).
			st.contByWindow[p.WindowID] = append([]protocol.ItemInstance(nil), p.Content...)
			st.contKindWindow[p.WindowID] = p.Container.ContainerID
		}
		var items []string
		for i, it := range p.Content {
			if it.Stack.NetworkID != 0 {
				items = append(items, fmt.Sprintf("%d:%s x%d #%d", i,
					st.itemNames[it.Stack.NetworkID], it.Stack.Count, it.StackNetworkID))
			}
		}
		fmt.Printf("INVENTORYCONTENT window=%d slots=%d container=%v items=%v\n",
			p.WindowID, len(p.Content), p.Container, items)
	case *packet.InventorySlot:
		st.slotItems[fmt.Sprintf("%d/%d/%d", p.WindowID, p.Container.ContainerID, p.Slot)] = p.NewItem
		fmt.Printf("INVENTORYSLOT window=%d slot=%d container=%v item=%s x%d #%d\n",
			p.WindowID, p.Slot, p.Container,
			st.itemNames[p.NewItem.Stack.NetworkID], p.NewItem.Stack.Count, p.NewItem.StackNetworkID)
	case *packet.ItemStackResponse:
		for _, r := range p.Responses {
			var parts []string
			for _, c := range r.ContainerInfo {
				for _, sl := range c.SlotInfo {
					parts = append(parts, fmt.Sprintf("c%d s%d x%d #%d",
						c.Container.ContainerID, sl.Slot, sl.Count, sl.StackNetworkID))
				}
			}
			st.responses = append(st.responses, stackResp{r.RequestID, r.Status, len(r.ContainerInfo), strings.Join(parts, " ")})
			fmt.Printf("ITEMSTACKRESPONSE id=%d status=%d containers=%d [%s]\n",
				r.RequestID, r.Status, len(r.ContainerInfo), strings.Join(parts, " "))
		}
	case *packet.AddActor:
		st.actorSeen[p.EntityType]++
		st.actorType[p.EntityRuntimeID] = p.EntityType
		st.lastActorByType[p.EntityType] = p.EntityRuntimeID
		st.actorPos[p.EntityRuntimeID] = p.Position
		fmt.Printf("ADDACTOR id=%d type=%s pos=(%.2f,%.2f,%.2f) vel=(%.2f,%.2f,%.2f)\n",
			p.EntityRuntimeID, p.EntityType, p.Position[0], p.Position[1], p.Position[2],
			p.Velocity[0], p.Velocity[1], p.Velocity[2])
	case *packet.AddItemActor:
		st.addItems++
		fmt.Printf("ADDITEM id=%d pos=(%.2f,%.2f,%.2f)\n",
			p.EntityRuntimeID, p.Position[0], p.Position[1], p.Position[2])
	case *packet.MoveActorAbsolute:
		st.actorPos[p.EntityRuntimeID] = p.Position
		moveCount[p.EntityRuntimeID]++
		if moveCount[p.EntityRuntimeID] <= 3 || moveCount[p.EntityRuntimeID]%20 == 0 {
			fmt.Printf("MOVE id=%d type=%s pos=(%.2f,%.2f,%.2f) flags=%d n=%d\n",
				p.EntityRuntimeID, st.actorType[p.EntityRuntimeID],
				p.Position[0], p.Position[1], p.Position[2], p.Flags, moveCount[p.EntityRuntimeID])
		}
	case *packet.RemoveActor:
		st.deadIDs[uint64(p.EntityUniqueID)] = true
		typ := st.actorType[uint64(p.EntityUniqueID)]
		if typ != "" {
			st.removedTypes[typ]++
		}
		fmt.Printf("REMOVE id=%d type=%s\n", p.EntityUniqueID, typ)
	case *packet.ActorEvent:
		typ := st.actorType[p.EntityRuntimeID]
		if p.EventType == packet.ActorEventDeath || p.EventType == packet.ActorEventInstantDeath {
			st.deathEvents[typ]++
			st.deadIDs[p.EntityRuntimeID] = true
		}
		fmt.Printf("ACTOREVENT id=%d type=%s event=%d data=%d\n",
			p.EntityRuntimeID, typ, p.EventType, p.EventData)
	case *packet.SetHealth:
		st.health = append(st.health, p.Health)
		st.healthAt = append(st.healthAt, healthObs{p.Health, time.Now()})
		if !st.fallStartedAt.IsZero() {
			st.healthAfterFall = append(st.healthAfterFall, p.Health)
		}
		fmt.Printf("SETHEALTH %d\n", p.Health)
	case *packet.MobEffect:
		st.mobEffects = append(st.mobEffects, fmt.Sprintf("id=%d op=%d effect=%d amp=%d dur=%d",
			p.EntityRuntimeID, p.Operation, p.EffectType, p.Amplifier, p.Duration))
		fmt.Printf("MOBEFFECT id=%d op=%d effect=%d amp=%d dur=%d\n",
			p.EntityRuntimeID, p.Operation, p.EffectType, p.Amplifier, p.Duration)
	case *packet.AddPlayer:
		st.addPlayers = append(st.addPlayers, p.Username)
		st.actorType[p.EntityRuntimeID] = "minecraft:player"
		st.actorPos[p.EntityRuntimeID] = p.Position
		fmt.Printf("ADDPLAYER id=%d user=%q pos=(%.2f,%.2f,%.2f)\n",
			p.EntityRuntimeID, p.Username, p.Position[0], p.Position[1], p.Position[2])
	case *packet.ContainerSetData:
		st.setData = append(st.setData, setDataObs{p.WindowID, p.Key, p.Value, time.Now()})
		fmt.Printf("CONTAINERSETDATA window=%d key=%d value=%d\n", p.WindowID, p.Key, p.Value)
	case *packet.PlayerEnchantOptions:
		var parts []string
		for _, o := range p.Options {
			parts = append(parts, fmt.Sprintf("cost=%d ench=%v", o.Cost, o.Enchantments.Enchantments))
		}
		st.enchantOpts = append(st.enchantOpts, enchantObs{len(p.Options), strings.Join(parts, "; "), time.Now()})
		fmt.Printf("ENCHANTOPTIONS n=%d %s\n", len(p.Options), strings.Join(parts, "; "))
	case *packet.Animate:
		fmt.Printf("ANIMATE id=%d action=%d\n", p.EntityRuntimeID, p.ActionType)
	case *packet.PlaySound:
		fmt.Printf("SOUND name=%s pos=(%.2f,%.2f,%.2f) vol=%.2f pitch=%.2f\n",
			p.SoundName, p.Position[0], p.Position[1], p.Position[2], p.Volume, p.Pitch)
	case *packet.UpdateBlock:
		st.updateBlocks = append(st.updateBlocks, blockUpdate{p.Position, p.NewBlockRuntimeID, time.Now()})
		fmt.Printf("UPDATEBLOCK pos=%v runtime=%d flags=%d layer=%d\n", p.Position, p.NewBlockRuntimeID, p.Flags, p.Layer)
	case *packet.SetTime:
		st.setTimes = append(st.setTimes, p.Time)
		fmt.Printf("SETTIME %d\n", p.Time)
	case *packet.UpdateTrade:
		st.trades = append(st.trades, tradeOpen{p.WindowID, p.Size, p.DisplayName, len(p.SerialisedOffers), time.Now()})
		fmt.Printf("UPDATETRADE window=%d type=%d size=%d tier=%d villager=%d name=%q offersBytes=%d\n",
			p.WindowID, p.WindowType, p.Size, p.TradeTier, p.VillagerUniqueID, p.DisplayName, len(p.SerialisedOffers))
	case *packet.BlockEvent:
		st.blockEvents++
		fmt.Printf("BLOCKEVENT pos=%v type=%d data=%d\n", p.Position, p.EventType, p.EventData)
	case *packet.MovePlayer:
		st.movePlayers = append(st.movePlayers,
			movePlayerObs{p.Position, p.Mode, time.Now(), p.EntityRuntimeID})
		fmt.Printf("MOVEPLAYER id=%d pos=(%.2f,%.2f,%.2f) mode=%d onGround=%v\n",
			p.EntityRuntimeID, p.Position[0], p.Position[1], p.Position[2], p.Mode, p.OnGround)
	case *packet.Respawn:
		st.respawns = append(st.respawns,
			respawnObs{p.State, p.Position, time.Now()})
		fmt.Printf("RESPAWN state=%d pos=(%.2f,%.2f,%.2f) id=%d\n",
			p.State, p.Position[0], p.Position[1], p.Position[2],
			p.EntityRuntimeID)
	case *packet.UpdateAbilities:
		st.abilitiesAt = append(st.abilitiesAt, time.Now())
		fmt.Printf("UPDATEABILITIES layers=%d\n",
			len(p.AbilityData.Layers))
	case *packet.NetworkChunkPublisherUpdate:
		st.publisherAt = append(st.publisherAt, time.Now())
		fmt.Printf("CHUNKPUBLISHER pos=%v radius=%d\n",
			p.Position, p.Radius)
	case *packet.UpdateAttributes:
		st.attributesAt = append(st.attributesAt, time.Now())
	case *packet.SetPlayerGameType:
		fmt.Printf("GAMETYPE %d\n", p.GameType)
	case *packet.LevelChunk:
		st.levelChunks++ // also counted via recorder
	case *packet.Disconnect:
		st.disconnect = p.Message
		fmt.Println("DISCONNECT:", p.Message)
	}
}

// stepRunner executes steps from a goroutine so reading (and
// decode-error reporting) continues while we sleep between steps.
type stepRunner struct {
	conn   *minecraft.Conn
	st     *state
	name   string
	pos    mgl32.Vec3 // last known feet position (spawn / authinput / fall)
	tick   uint64
	selfID uint64
	reqID  int32
	addr   string // server address (multiplayer second client)
}

func (r *stepRunner) run(steps []string) {
	n := 0
	for _, step := range steps {
		switch {
		case strings.HasPrefix(step, "sleep:"):
			s, _ := strconv.ParseFloat(strings.TrimPrefix(step, "sleep:"), 64)
			fmt.Printf("STEP sleep %.1fs\n", s)
			time.Sleep(time.Duration(s * float64(time.Second)))
		case strings.HasPrefix(step, "chat:"):
			msg := strings.TrimPrefix(step, "chat:")
			fmt.Println("STEP chat:", msg)
			_ = r.conn.WritePacket(&packet.Text{
				TextType: packet.TextTypeChat, SourceName: r.name, Message: msg,
			})
			time.Sleep(400 * time.Millisecond)
		case strings.HasPrefix(step, "break:"):
			pos, ok := parseBlockPos(strings.TrimPrefix(step, "break:"))
			if !ok {
				r.st.stepError("bad break step %q", step)
				continue
			}
			fmt.Println("STEP break:", pos)
			r.useItem(protocol.UseItemActionBreakBlock, pos, 1)
			time.Sleep(400 * time.Millisecond)
		case strings.HasPrefix(step, "interact:"):
			parts := strings.Split(strings.TrimPrefix(step, "interact:"), ",")
			face := int32(1)
			if len(parts) == 4 {
				if v, err := strconv.ParseInt(strings.TrimSpace(parts[3]), 10, 32); err == nil {
					face = int32(v)
				}
				parts = parts[:3]
			}
			pos, ok := parseBlockPos(strings.Join(parts, ","))
			if !ok {
				r.st.stepError("bad interact step %q", step)
				continue
			}
			fmt.Println("STEP interact:", pos, "face", face)
			r.useItem(protocol.UseItemActionClickBlock, pos, face)
			time.Sleep(400 * time.Millisecond)
		case strings.HasPrefix(step, "mark:"):
			label := strings.TrimPrefix(step, "mark:")
			r.st.mu.Lock()
			m := mark{lastRuntime: map[protocol.BlockPos]uint32{},
				trades: len(r.st.trades), setTimes: len(r.st.setTimes),
				chats: len(r.st.chats), levelChunks: r.st.levelChunks,
				villagers: r.st.actorSeen["minecraft:villager"]}
			for _, u := range r.st.updateBlocks {
				m.lastRuntime[u.pos] = u.runtime
			}
			r.st.marks[label] = m
			r.st.mu.Unlock()
			fmt.Println("STEP mark:", label)
		case strings.HasPrefix(step, "interact-entity:"):
			typ := strings.TrimPrefix(step, "interact-entity:")
			r.interactEntity(typ)
		case step == "crafting-scenario":
			r.craftingScenario()
		case step == "graphical-scenario":
			r.graphicalScenario()
		case strings.HasPrefix(step, "gfx-snapshot:"):
			r.snapshot(strings.TrimPrefix(step, "gfx-snapshot:"))
		case step == "death-respawn":
			r.deathRespawn()
		case step == "tp-to-locate":
			r.tpToLocate()
		case step == "mark-fall":
			r.st.mu.Lock()
			r.st.fallStartedAt = time.Now()
			r.st.fallBaseline = 20
			if n := len(r.st.health); n > 0 {
				r.st.fallBaseline = r.st.health[n-1]
			}
			r.st.healthAfterFall = nil
			r.st.mu.Unlock()
			fmt.Println("STEP mark-fall")
		case step == "close-container":
			r.st.mu.Lock()
			last := r.st.lastContainer
			r.st.mu.Unlock()
			if last == nil {
				r.st.stepError("close-container with no ContainerOpen seen")
				continue
			}
			fmt.Printf("STEP close-container window=%d type=%d\n", last.windowID, last.typ)
			_ = r.conn.WritePacket(&packet.ContainerClose{
				WindowID: last.windowID, ContainerType: last.typ,
			})
			time.Sleep(400 * time.Millisecond)
		case strings.HasPrefix(step, "move:"):
			r.moveStep(strings.TrimPrefix(step, "move:"))
		case strings.HasPrefix(step, "authinput:"):
			pos, ok := parseVec3(strings.TrimPrefix(step, "authinput:"))
			if !ok {
				r.st.stepError("bad authinput step %q", step)
				continue
			}
			fmt.Println("STEP authinput feet:", pos)
			r.authInput(pos)
			time.Sleep(100 * time.Millisecond)
		case strings.HasPrefix(step, "fall:"):
			h, err := strconv.ParseFloat(strings.TrimPrefix(step, "fall:"), 64)
			if err != nil || h <= 0 {
				r.st.stepError("bad fall step %q", step)
				continue
			}
			r.fall(float32(h))
		case strings.HasPrefix(step, "attack-nearest:"), strings.HasPrefix(step, "attack-last:"):
			last := strings.HasPrefix(step, "attack-last:")
			rest := step[strings.Index(step, ":")+1:]
			hits := 20
			typ := rest
			if i := strings.LastIndex(rest, ":"); i > 0 {
				if v, err := strconv.Atoi(rest[i+1:]); err == nil {
					hits, typ = v, rest[:i]
				}
			}
			r.attack(typ, hits, last)
		case strings.HasPrefix(step, "/"):
			n++
			fmt.Println("STEP cmd:", step)
			if strings.HasPrefix(step, "/summon pig") {
				r.st.mu.Lock()
				r.st.pigSummonedItems = r.st.addItems
				r.st.mu.Unlock()
			}
			_ = r.conn.WritePacket(&packet.CommandRequest{
				CommandLine: step,
				CommandOrigin: protocol.CommandOrigin{
					Origin:    protocol.CommandOriginPlayer,
					UUID:      [16]byte{1, 2, 3},
					RequestID: fmt.Sprintf("test%d", n),
				},
			})
			time.Sleep(400 * time.Millisecond)
		default:
			r.st.stepError("unknown step %q", step)
		}
	}
	fmt.Println("STEPS DONE")
}

func parseBlockPos(s string) (protocol.BlockPos, bool) {
	parts := strings.Split(s, ",")
	if len(parts) != 3 {
		return protocol.BlockPos{}, false
	}
	var pos [3]int32
	for i, part := range parts {
		v, err := strconv.ParseInt(strings.TrimSpace(part), 10, 32)
		if err != nil {
			return protocol.BlockPos{}, false
		}
		pos[i] = int32(v)
	}
	return protocol.BlockPos(pos), true
}

func parseVec3(s string) (mgl32.Vec3, bool) {
	parts := strings.Split(s, ",")
	if len(parts) != 3 {
		return mgl32.Vec3{}, false
	}
	var pos mgl32.Vec3
	for i, part := range parts {
		v, err := strconv.ParseFloat(strings.TrimSpace(part), 32)
		if err != nil {
			return mgl32.Vec3{}, false
		}
		pos[i] = float32(v)
	}
	return pos, true
}

func (r *stepRunner) useItem(action uint32, pos protocol.BlockPos, face int32) {
	_ = r.conn.WritePacket(&packet.InventoryTransaction{
		TransactionData: &protocol.UseItemTransactionData{
			ActionType:    action,
			TriggerType:   protocol.TriggerTypePlayerInput,
			BlockPosition: pos,
			BlockFace:     face,
			HotBarSlot:    0,
			Position:      mgl32.Vec3{r.pos[0], r.pos[1] + 1.621, r.pos[2]},
		},
	})
}

// authInput sends one PlayerAuthInput for the given feet position
// (the packet carries eye position; server subtracts EYE_HEIGHT).
func (r *stepRunner) authInput(feet mgl32.Vec3) {
	r.tick++
	eye := mgl32.Vec3{feet[0], feet[1] + 1.621, feet[2]}
	// gophertunnel's Writer.Bitset panics on an all-zero bitset
	// (big.Int Bits() is empty), so set a harmless flag.
	input := protocol.NewBitset(packet.PlayerAuthInputBitsetSize)
	input.Set(packet.InputFlagClientAckServerData)
	_ = r.conn.WritePacket(&packet.PlayerAuthInput{
		Position:  eye,
		InputData: input,
		InputMode: packet.InputModeTouch,
		PlayMode:  packet.PlayModeNormal,
		Tick:      r.tick,
		Delta:     eye.Sub(mgl32.Vec3{r.pos[0], r.pos[1] + 1.621, r.pos[2]}),
	})
	r.pos = feet
}

// fall descends height blocks from the current position in small
// auth-input steps (server movement correction rejects big jumps).
// The scenario teleports the player up first, so the first input
// matches the server-side position.
func (r *stepRunner) fall(height float32) {
	top := r.pos
	ground := mgl32.Vec3{top[0], top[1] - height, top[2]}
	r.st.mu.Lock()
	if r.st.fallStartedAt.IsZero() {
		r.st.fallStartedAt = time.Now()
		r.st.fallBaseline = 20
	}
	r.st.mu.Unlock()
	fmt.Printf("STEP fall %.1f from y=%.2f to y=%.2f\n", height, top[1], ground[1])
	// Settle at the top so the server registers airborne peak Y.
	for i := 0; i < 3; i++ {
		r.authInput(top)
		time.Sleep(60 * time.Millisecond)
	}
	for y := top[1]; y > ground[1]; y -= 0.45 {
		r.authInput(mgl32.Vec3{ground[0], y, ground[2]})
		time.Sleep(60 * time.Millisecond)
	}
	for i := 0; i < 5; i++ {
		r.authInput(ground)
		time.Sleep(60 * time.Millisecond)
	}
}

// attack melees an actor of the given type (nearest, or the
// last-added one when last is set), re-resolving the target before
// every hit and /tp-chasing it into melee range every few hits
// (mobs flee; a static player quickly ends up out of range and
// every swing silently misses). Needs op for the /tp chase.
func (r *stepRunner) attack(typ string, hits int, last bool) {
	fmt.Printf("STEP attack %s x%d last=%v\n", typ, hits, last)
	for i := 0; i < hits; i++ {
		r.st.mu.Lock()
		var target uint64
		if last {
			target = r.st.lastActorByType[typ]
		} else {
			best := float32(math.MaxFloat32)
			for id, t := range r.st.actorType {
				if t != typ {
					continue
				}
				if d := r.st.actorPos[id].Sub(r.pos).Len(); d < best {
					best, target = d, id
				}
			}
		}
		targetPos := r.st.actorPos[target]
		dead := target != 0 && r.st.deadIDs[target]
		r.st.mu.Unlock()
		if dead {
			fmt.Println("STEP attack: target dead")
			return
		}
		if target == 0 {
			r.st.stepError("attack: no %s seen", typ)
			return
		}
		if i%3 == 0 {
			// Chase: teleport next to the target (op command).
			tx := int(math.Floor(float64(targetPos[0]))) + 1
			ty := int(math.Floor(float64(targetPos[1])))
			tz := int(math.Floor(float64(targetPos[2])))
			_ = r.conn.WritePacket(&packet.CommandRequest{
				CommandLine: fmt.Sprintf("/tp %s %d %d %d", r.name, tx, ty, tz),
				CommandOrigin: protocol.CommandOrigin{
					Origin:    protocol.CommandOriginPlayer,
					UUID:      [16]byte{1, 2, 3},
					RequestID: fmt.Sprintf("chase%d", i),
				},
			})
			r.pos = mgl32.Vec3{float32(tx) + 0.5, float32(ty), float32(tz) + 0.5}
			time.Sleep(350 * time.Millisecond)
		}
		_ = r.conn.WritePacket(&packet.InventoryTransaction{
			TransactionData: &protocol.UseItemOnEntityTransactionData{
				TargetEntityRuntimeID: target,
				ActionType:            protocol.UseItemOnEntityActionAttack,
				HotBarSlot:            0,
				Position:              mgl32.Vec3{r.pos[0], r.pos[1] + 1.621, r.pos[2]},
			},
		})
		time.Sleep(550 * time.Millisecond)
	}
}

// deathRespawn drives the exact phone death flow (072-respawn):
// /kill self -> server Respawn state 0 (searching) + SetHealth 0 ->
// client PlayerAction PlayerActionRespawn (7, the Respawn button) ->
// server Respawn state 1 (ready, at spawn) -> client Respawn
// state 2 (client-ready) -> server must restore health/HUD/chunks/
// inventory and MovePlayer-teleport to spawn. Before the fix the
// server ignored action 7 and waited for a Respawn state 1 the
// client never sends, so the phone stuck on the death screen.
func (r *stepRunner) deathRespawn() {
	waitFor := func(what string, timeout time.Duration,
		cond func(*state) bool) bool {
		deadline := time.Now().Add(timeout)
		for time.Now().Before(deadline) {
			r.st.mu.Lock()
			ok := cond(r.st)
			r.st.mu.Unlock()
			if ok {
				return true
			}
			time.Sleep(100 * time.Millisecond)
		}
		r.st.stepError("death-respawn: timeout waiting for %s", what)
		return false
	}
	fmt.Println("STEP death-respawn: /kill @s")
	r.cmd("/kill @s")
	if !waitFor("Respawn state 0 + SetHealth 0", 6*time.Second,
		func(st *state) bool {
			saw0, sawH0 := false, false
			for _, o := range st.respawns {
				saw0 = saw0 || o.state == packet.RespawnStateSearchingForSpawn
			}
			for _, h := range st.healthAt {
				sawH0 = sawH0 || h.health == 0
			}
			return saw0 && sawH0
		}) {
		return
	}
	fmt.Println("STEP death-respawn: PlayerAction respawn (button)")
	_ = r.conn.WritePacket(&packet.PlayerAction{
		EntityRuntimeID: r.selfID,
		ActionType:      protocol.PlayerActionRespawn,
	})
	var readyPos mgl32.Vec3
	if !waitFor("Respawn state 1 (ready-to-spawn)", 6*time.Second,
		func(st *state) bool {
			for _, o := range st.respawns {
				if o.state == packet.RespawnStateReadyToSpawn {
					readyPos = o.pos
					return true
				}
			}
			return false
		}) {
		return
	}
	fmt.Println("STEP death-respawn: Respawn client-ready at", readyPos)
	r.st.mu.Lock()
	r.st.respawnMark = time.Now()
	r.st.mu.Unlock()
	_ = r.conn.WritePacket(&packet.Respawn{
		Position:        readyPos,
		State:           packet.RespawnStateClientReadyToSpawn,
		EntityRuntimeID: r.selfID,
	})
	r.pos = readyPos
	waitFor("SetHealth 20 after client-ready", 6*time.Second,
		func(st *state) bool {
			for _, h := range st.healthAt {
				if h.health == 20 && !h.at.Before(st.respawnMark) {
					return true
				}
			}
			return false
		})
	time.Sleep(1200 * time.Millisecond)
	r.authInput(readyPos)
}

func assertDeathRespawn(st *state, add func(string, bool, string)) {
	st.mu.Lock()
	defer st.mu.Unlock()
	var states []byte
	var ready *respawnObs
	for i := range st.respawns {
		states = append(states, st.respawns[i].state)
		if st.respawns[i].state == packet.RespawnStateReadyToSpawn {
			ready = &st.respawns[i]
		}
	}
	add("respawn-searching-then-ready",
		len(states) >= 2 && states[0] == 0 && ready != nil,
		fmt.Sprintf("server Respawn states=%v", states))
	add("respawn-no-server-state2",
		func() bool {
			for _, s := range states {
				if s == packet.RespawnStateClientReadyToSpawn {
					return false
				}
			}
			return true
		}(), "state 2 is client->server only")
	mark := st.respawnMark
	after := func(ts []time.Time) bool {
		for _, t := range ts {
			if !mark.IsZero() && !t.Before(mark) {
				return true
			}
		}
		return false
	}
	health20, health0 := false, false
	for _, h := range st.healthAt {
		health0 = health0 || h.health == 0
		if h.health == 20 && !mark.IsZero() && !h.at.Before(mark) {
			health20 = true
		}
	}
	add("respawn-health-0-then-20", health0 && health20,
		fmt.Sprintf("health=%v", st.health))
	teleport := false
	var tpPos mgl32.Vec3
	for _, m := range st.movePlayers {
		if m.mode == 2 && !mark.IsZero() && !m.at.Before(mark) {
			teleport, tpPos = true, m.pos
		}
	}
	add("respawn-moveplayer-teleport", teleport,
		fmt.Sprintf("MovePlayer mode=2 pos=%v ready=%v", tpPos, ready))
	add("respawn-abilities-after", after(st.abilitiesAt),
		"UpdateAbilities after client-ready (HUD restore)")
	add("respawn-attributes-after", after(st.attributesAt),
		"UpdateAttributes after client-ready")
	add("respawn-publisher-after", after(st.publisherAt),
		"NetworkChunkPublisherUpdate after client-ready")
	add("respawn-inventory-after", after(st.invContentAt),
		"InventoryContent after client-ready")
	alive := false
	for _, c := range st.chats {
		if strings.Contains(c, "respawn-alive") {
			alive = true
		}
	}
	add("respawn-chat-alive", alive, "chat echo after respawn")
}
