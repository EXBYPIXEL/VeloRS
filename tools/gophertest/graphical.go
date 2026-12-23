package main

// Graphical headless client (072-graphical-client, worker S).
//
// EXBY asked for a graphical copy of the Minecraft client so velors
// can be checked one system at a time, fast, without his phone.
// This is NOT that, and must never be sold as that: there is no
// Bedrock renderer here, no vanilla textures/models/animations, no
// lighting engine, no client physics/prediction. What it IS: the
// existing gophertunnel protocol-766 client extended with a world
// model decoded from the real packets (LevelChunk subchunk
// palettes incl. the pre-spawn burst captured via PacketFunc,
// UpdateBlock, BlockActorData, AddActor/MoveActorAbsolute/
// SetActorData metadata, Animate/ActorEvent/LevelEvent/sounds,
// HUD attributes, inventory/container sync, PlayerList/PlayerSkin,
// ChangeDimension, Respawn), rendered headlessly to PNG
// (top-down map, vertical cross-section, first-person-ish voxel
// raycast, HUD/inventory panel, relayed skin) plus an automated
// scenario that drives join/surface/chest/crafting/creative/mob
// animation-metadata/village/dimension/TNT/respawn/TPS checks and
// snapshots each stage. Block colours are a hand palette by block
// name (hash -> name via data/block_registry.txt + the same FNV-1a
// state hash the server uses); a pretty picture here proves the
// packets carried that world, not that the real client renders it
// correctly. Phone test stays ground truth.

import (
	"encoding/json"
	"fmt"
	"math"
	"net"
	"os"
	"path/filepath"
	"regexp"
	"sort"
	"strconv"
	"strings"
	"sync"
	"time"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

type gfxBlockDef struct {
	name   string
	states string
	solid  bool
}

type gfxEntity struct {
	id       uint64
	typ      string
	pos      mgl32.Vec3
	vel      mgl32.Vec3
	yaw      float32
	metadata map[uint32]any
	attrs    map[string]float32
	moves    int
	dead     bool
	seenAt   time.Time
	lastAt   time.Time
}

type gfxSurface struct {
	y    int32
	hash int32
}

type gfxSnapshotInfo struct {
	Label       string     `json:"label"`
	At          string     `json:"at"`
	Dimension   int32      `json:"dimension"`
	PlayerPos   [3]float32 `json:"player_pos"`
	Chunks      int        `json:"chunks_decoded_total"`
	Blocks      int        `json:"blocks_non_air_total"`
	Entities    int        `json:"entities_live"`
	Health      float32    `json:"health"`
	Gamemode    int32      `json:"gamemode"`
	RenderMs    int64      `json:"render_ms"`
	Files       []string   `json:"files"`
	TopBlocks   []string   `json:"top_surface_blocks_nearby"`
	EntityTypes []string   `json:"entity_types_nearby"`
}

type gfxState struct {
	mu      sync.Mutex
	enabled bool
	outDir  string
	start   time.Time

	registry     map[int32]gfxBlockDef
	registryPath string
	airHash      int32
	unknownHash  map[int32]int

	chunks       map[[3]int32]bool       // dim,cx,cz
	chunkCount   map[int32]int           // per dimension, incl. re-sends
	blocks       map[[4]int32]int32      // dim,x,y,z -> runtime hash (non-air)
	chunkBlocks  map[[3]int32][][4]int32 // dim,cx,cz -> keys (fast evict/render)
	surface      map[[3]int32]gfxSurface
	biomes       map[[3]int32]int32 // dim,x,z
	blockEnts    map[[4]int32]string
	chunkErrs    []string
	chunkBytes   int64
	subChunks    int
	tailBytes    int64
	firstChunkAt time.Time

	entities map[uint64]*gfxEntity
	// animation / event metadata counters
	animate       map[int32]int
	animateEntity int
	actorEvents   map[byte]int
	levelEvents   map[int32]int
	levelSounds   map[uint32]int
	playSounds    map[string]int
	particles     map[string]int
	setActorData  int
	metadataKeys  map[uint32]int
	maxSwell      int32
	usingItemSeen bool
	explosions    []string

	playerPos       mgl32.Vec3
	playerYaw       float32
	playerPitch     float32
	dimension       int32
	dimChanges      []int32
	gamemode        int32
	gamemodeChanges []int32
	health          float32
	attrs           map[string]float32
	effects         []string
	title           string
	boss            string
	worldTime       int32
	abilities       int
	respawnStates   []byte

	textures   *gfxTextures
	textureDir string
	only       map[string]bool
	arrowSeen  int
	primedTNT  int
	checks     []assertion
	snapshots  []gfxSnapshotInfo
	done       chan struct{}
	doneOnce   sync.Once
}

func newGfxState() *gfxState {
	return &gfxState{
		start:        time.Now(),
		registry:     map[int32]gfxBlockDef{},
		unknownHash:  map[int32]int{},
		chunks:       map[[3]int32]bool{},
		chunkCount:   map[int32]int{},
		blocks:       map[[4]int32]int32{},
		chunkBlocks:  map[[3]int32][][4]int32{},
		surface:      map[[3]int32]gfxSurface{},
		biomes:       map[[3]int32]int32{},
		blockEnts:    map[[4]int32]string{},
		entities:     map[uint64]*gfxEntity{},
		animate:      map[int32]int{},
		actorEvents:  map[byte]int{},
		levelEvents:  map[int32]int{},
		levelSounds:  map[uint32]int{},
		playSounds:   map[string]int{},
		particles:    map[string]int{},
		metadataKeys: map[uint32]int{},
		attrs:        map[string]float32{},
		health:       -1,
		gamemode:     -1,
		done:         make(chan struct{}),
	}
}

// configure enables capture. Must run before Dial so the pre-spawn
// LevelChunk burst (consumed inside DoSpawn, never seen by the read
// loop) is captured through PacketFunc.
func (g *gfxState) configure(outDir, registryPath, textureDir, onlyCSV string) {
	g.mu.Lock()
	defer g.mu.Unlock()
	g.enabled = true
	if outDir == "" {
		outDir = defaultGfxOutDir()
	}
	g.outDir = outDir
	_ = os.MkdirAll(outDir, 0o755)
	if registryPath == "" {
		registryPath = findRegistry()
	}
	g.registryPath = registryPath
	if registryPath != "" {
		if err := g.loadRegistry(registryPath); err != nil {
			fmt.Println("GFX registry load failed:", err)
		}
	}
	if onlyCSV != "" {
		g.only = map[string]bool{}
		for _, id := range strings.Split(onlyCSV, ",") {
			g.only[strings.TrimSpace(id)] = true
		}
	}
	if textureDir == "" {
		textureDir = findResourcePack()
	}
	g.textureDir = textureDir
	if textureDir != "" {
		if tex, err := loadTextures(textureDir); err == nil {
			g.textures = tex
			fmt.Printf("GFX vanilla textures (local only, Mojang EULA): %s blocks.json=%d terrain=%d items=%d\n",
				textureDir, len(tex.blocks), len(tex.terrain), len(tex.items))
		} else {
			fmt.Println("GFX texture load failed, colour palette fallback:", err)
		}
	} else {
		fmt.Println("GFX no local resource pack found, colour palette fallback")
	}
	g.airHash = gfxBlockHash("minecraft:air", nil)
	fmt.Printf("GFX enabled out=%s registry=%s blocks=%d states=%d\n",
		g.outDir, g.registryPath, len(g.registryNames()), len(g.registry))
}

func (g *gfxState) registryNames() map[string]bool {
	names := map[string]bool{}
	for _, d := range g.registry {
		names[d.name] = true
	}
	return names
}

func defaultGfxOutDir() string {
	stamp := time.Now().Format("20060102-150405")
	if _, err := os.Stat(filepath.Join("..", "..", "data", "block_registry.txt")); err == nil {
		return filepath.Join("..", "graphical-client", "qa", stamp)
	}
	if _, err := os.Stat(filepath.Join("tools", "gophertest")); err == nil {
		return filepath.Join("tools", "graphical-client", "qa", stamp)
	}
	return filepath.Join("graphical-qa", stamp)
}

func findRegistry() string {
	cands := []string{
		filepath.Join("..", "..", "data", "block_registry.txt"),
		filepath.Join("data", "block_registry.txt"),
		filepath.Join("..", "data", "block_registry.txt"),
	}
	if exe, err := os.Executable(); err == nil {
		dir := filepath.Dir(exe)
		cands = append(cands,
			filepath.Join(dir, "..", "..", "data", "block_registry.txt"),
			filepath.Join(dir, "..", "data", "block_registry.txt"))
	}
	for _, c := range cands {
		if _, err := os.Stat(c); err == nil {
			return c
		}
	}
	return ""
}

// --- block registry: hash -> name/states (mirrors src/registry.rs
// + src/codec.rs block_hash; read-only data file, no src edits) ---

type gfxStateVal struct {
	key string
	tag byte
	val []byte
}

func gfxNBTString(b []byte, s string) []byte {
	b = append(b, byte(len(s)), byte(len(s)>>8))
	return append(b, s...)
}

func gfxBlockHash(name string, states []gfxStateVal) int32 {
	data := []byte{0x0A, 0, 0, 0x08}
	data = gfxNBTString(data, "name")
	data = gfxNBTString(data, name)
	data = append(data, 0x0A)
	data = gfxNBTString(data, "states")
	sorted := append([]gfxStateVal(nil), states...)
	sort.Slice(sorted, func(i, j int) bool { return sorted[i].key < sorted[j].key })
	for _, s := range sorted {
		data = append(data, s.tag)
		data = gfxNBTString(data, s.key)
		data = append(data, s.val...)
	}
	data = append(data, 0, 0)
	var h uint32 = 0x811C9DC5
	for _, c := range data {
		h ^= uint32(c)
		h *= 0x01000193
	}
	return int32(h)
}

func (g *gfxState) loadRegistry(path string) error {
	raw, err := os.ReadFile(path)
	if err != nil {
		return err
	}
	var keyNames []string
	var keyTypes []byte
	var keyStrVals [][]string
	for _, line := range strings.Split(string(raw), "\n") {
		if strings.HasPrefix(line, "K|") {
			for _, entry := range strings.Split(line[2:], ";") {
				parts := strings.Split(entry, "~")
				if len(parts) < 2 {
					continue
				}
				keyNames = append(keyNames, parts[0])
				keyTypes = append(keyTypes, parts[1][0])
				if len(parts) > 2 {
					keyStrVals = append(keyStrVals, strings.Split(parts[2], ","))
				} else {
					keyStrVals = append(keyStrVals, nil)
				}
			}
			continue
		}
		if line == "" || strings.HasPrefix(line, "H|") || strings.HasPrefix(line, "S|") {
			continue
		}
		f := strings.Split(line, "|")
		if len(f) < 9 {
			continue
		}
		name := "minecraft:" + f[0]
		solid := f[4] == "1"
		var skeyIdx []int
		if f[7] != "" {
			for _, s := range strings.Split(f[7], ",") {
				if v, err := strconv.Atoi(s); err == nil {
					skeyIdx = append(skeyIdx, v)
				}
			}
		}
		for _, enc := range strings.Split(f[8], ";") {
			var states []gfxStateVal
			var desc []string
			if len(skeyIdx) > 0 {
				vals := strings.Split(enc, ",")
				for j, ki := range skeyIdx {
					if ki >= len(keyNames) || j >= len(vals) {
						continue
					}
					n, _ := strconv.ParseInt(vals[j], 10, 64)
					switch keyTypes[ki] {
					case 's':
						sv := ""
						if int(n) < len(keyStrVals[ki]) {
							sv = keyStrVals[ki][n]
						}
						states = append(states, gfxStateVal{keyNames[ki], 8, gfxNBTString(nil, sv)})
						desc = append(desc, keyNames[ki]+"="+sv)
					case 'b':
						states = append(states, gfxStateVal{keyNames[ki], 1, []byte{byte(n)}})
						desc = append(desc, fmt.Sprintf("%s=%d", keyNames[ki], n))
					default:
						v := int32(n)
						states = append(states, gfxStateVal{keyNames[ki], 3,
							[]byte{byte(v), byte(v >> 8), byte(v >> 16), byte(v >> 24)}})
						desc = append(desc, fmt.Sprintf("%s=%d", keyNames[ki], n))
					}
				}
			}
			h := gfxBlockHash(name, states)
			if _, ok := g.registry[h]; !ok {
				g.registry[h] = gfxBlockDef{name: name, states: strings.Join(desc, ","), solid: solid}
			}
		}
	}
	return nil
}

func (g *gfxState) blockName(hash int32) string {
	if d, ok := g.registry[hash]; ok {
		return d.name
	}
	return fmt.Sprintf("unknown#%d", hash)
}

func (g *gfxState) isAir(hash int32) bool {
	if hash == g.airHash {
		return true
	}
	switch g.blockName(hash) {
	case "minecraft:air", "minecraft:cave_air", "minecraft:void_air":
		return true
	}
	return false
}

// --- raw LevelChunk capture (pre-spawn + post-spawn) ---

type gfxReader struct {
	buf []byte
	pos int
}

func (r *gfxReader) varuint() (uint64, bool) {
	var v uint64
	var shift uint
	for {
		if r.pos >= len(r.buf) || shift > 63 {
			return 0, false
		}
		b := r.buf[r.pos]
		r.pos++
		v |= uint64(b&0x7F) << shift
		if b&0x80 == 0 {
			return v, true
		}
		shift += 7
	}
}

func (r *gfxReader) varint() (int64, bool) {
	v, ok := r.varuint()
	return int64(v>>1) ^ -int64(v&1), ok
}

// gfxRawPacket is called from PacketFunc for every packet; only
// LevelChunk is decoded here (the client never sends one, so no
// direction check is needed). Everything else flows through
// observeGfx after spawn.
func gfxRawPacket(st *state, header packet.Header, payload []byte, src, dst net.Addr) {
	if header.PacketID != packet.IDLevelChunk {
		return
	}
	g := st.gfx
	g.mu.Lock()
	defer g.mu.Unlock()
	if !g.enabled {
		return
	}
	if err := g.decodeLevelChunk(payload); err != nil {
		msg := err.Error()
		if len(g.chunkErrs) < 20 {
			g.chunkErrs = append(g.chunkErrs, msg)
		}
		fmt.Println("GFX chunk decode error:", msg)
	}
}

func (g *gfxState) decodeLevelChunk(payload []byte) error {
	r := &gfxReader{buf: payload}
	cx64, ok1 := r.varint()
	cz64, ok2 := r.varint()
	dim64, ok3 := r.varint()
	subCount, ok4 := r.varuint()
	if !ok1 || !ok2 || !ok3 || !ok4 {
		return fmt.Errorf("levelchunk header truncated")
	}
	cx, cz, dim := int32(cx64), int32(cz64), int32(dim64)
	if subCount >= 0xFFFFFFFE {
		return fmt.Errorf("levelchunk %d,%d dim%d subchunk-request mode %d not decoded (limit)", cx, cz, dim, subCount)
	}
	if r.pos >= len(payload) {
		return fmt.Errorf("levelchunk %d,%d truncated cache flag", cx, cz)
	}
	cache := payload[r.pos] != 0
	r.pos++
	if cache {
		for i := uint64(0); i < subCount+1; i++ {
			if r.pos+8 > len(payload) {
				return fmt.Errorf("levelchunk %d,%d truncated blob hashes", cx, cz)
			}
			r.pos += 8
		}
		return fmt.Errorf("levelchunk %d,%d blob-cache mode not decoded (limit)", cx, cz)
	}
	rawLen, ok := r.varuint()
	if !ok || r.pos+int(rawLen) > len(payload) {
		return fmt.Errorf("levelchunk %d,%d raw payload len %d beyond packet %d", cx, cz, rawLen, len(payload))
	}
	raw := payload[r.pos : r.pos+int(rawLen)]
	g.chunkBytes += int64(len(raw))
	if g.firstChunkAt.IsZero() {
		g.firstChunkAt = time.Now()
	}
	minSubY := int32(-4) // overworld y -64..
	biomeSubs := 24
	if dim == 1 {
		minSubY, biomeSubs = 0, 8
	} else if dim == 2 {
		minSubY, biomeSubs = 0, 16
	}
	// Drop stale blocks of a re-sent chunk first (indexed, not a
	// full-map scan: millions of blocks made decode O(n^2)).
	ck := [3]int32{dim, cx, cz}
	for _, key := range g.chunkBlocks[ck] {
		delete(g.blocks, key)
	}
	delete(g.chunkBlocks, ck)
	for lx := int32(0); lx < 16; lx++ {
		for lz := int32(0); lz < 16; lz++ {
			delete(g.surface, [3]int32{dim, cx*16 + lx, cz*16 + lz})
		}
	}
	pos := 0
	for i := uint64(0); i < subCount; i++ {
		subY := minSubY + int32(i)
		n, err := g.decodeSubChunk(raw[pos:], dim, cx, cz, subY)
		if err != nil {
			return fmt.Errorf("chunk %d,%d dim%d subY%d: %w", cx, cz, dim, subY, err)
		}
		pos += n
		g.subChunks++
	}
	// Biome storages (same paletted form, values are biome ids).
	for i := 0; i < biomeSubs; i++ {
		vals, n, err := decodePaletted(raw[pos:])
		if err != nil {
			return fmt.Errorf("chunk %d,%d dim%d biome %d: %w", cx, cz, dim, i, err)
		}
		pos += n
		if dim == 0 && i == 8 || dim != 0 && i == 4 {
			for lx := int32(0); lx < 16; lx++ {
				for lz := int32(0); lz < 16; lz++ {
					g.biomes[[3]int32{dim, cx*16 + lx, cz*16 + lz}] = vals[(lx<<8)|(lz<<4)]
				}
			}
		}
	}
	if pos < len(raw) {
		border := int(raw[pos])
		pos++
		// Border blocks: count * (x,z) bytes in vanilla; velors sends 0.
		pos += border * 2
		if pos < len(raw) {
			g.tailBytes += int64(len(raw) - pos) // block-entity NBT tail
		}
	}
	g.chunks[[3]int32{dim, cx, cz}] = true
	g.chunkCount[dim]++
	return nil
}

func (g *gfxState) decodeSubChunk(data []byte, dim, cx, cz, subY int32) (int, error) {
	if len(data) < 2 {
		return 0, fmt.Errorf("truncated subchunk")
	}
	version := data[0]
	pos := 1
	layers := 1
	switch version {
	case 8:
		layers = int(data[1])
		pos = 2
	case 9:
		if len(data) < 3 {
			return 0, fmt.Errorf("truncated subchunk v9")
		}
		layers = int(data[1])
		subY = int32(int8(data[2]))
		pos = 3
	case 1:
		// Legacy single storage, no layer count.
	default:
		return 0, fmt.Errorf("unknown subchunk version %d", version)
	}
	for layer := 0; layer < layers; layer++ {
		vals, n, err := decodePaletted(data[pos:])
		if err != nil {
			return 0, err
		}
		pos += n
		if layer > 0 {
			continue // waterlogging layer: counted, not rendered (limit)
		}
		for lx := int32(0); lx < 16; lx++ {
			for lz := int32(0); lz < 16; lz++ {
				base := (lx << 8) | (lz << 4)
				x, z := cx*16+lx, cz*16+lz
				for ly := int32(0); ly < 16; ly++ {
					hash := vals[base|ly]
					if g.isAir(hash) {
						continue
					}
					y := subY*16 + ly
					bk := [4]int32{dim, x, y, z}
					g.blocks[bk] = hash
					ck := [3]int32{dim, cx, cz}
					g.chunkBlocks[ck] = append(g.chunkBlocks[ck], bk)
					if _, ok := g.registry[hash]; !ok {
						g.unknownHash[hash]++
					}
					if dim == 1 && y >= 124 {
						continue // nether bedrock ceiling is not the surface
					}
					sk := [3]int32{dim, x, z}
					if cur, ok := g.surface[sk]; !ok || y > cur.y {
						g.surface[sk] = gfxSurface{y: y, hash: hash}
					}
				}
			}
		}
	}
	return pos, nil
}

// decodePaletted decodes one paletted storage (4096 values,
// index = lx<<8 | lz<<4 | ly). Returns values + bytes consumed.
func decodePaletted(data []byte) ([]int32, int, error) {
	if len(data) == 0 {
		return nil, 0, fmt.Errorf("empty paletted storage")
	}
	header := data[0]
	r := &gfxReader{buf: data, pos: 1}
	if header == 0x01 {
		v, ok := r.varint()
		if !ok {
			return nil, 0, fmt.Errorf("uniform storage truncated")
		}
		vals := make([]int32, 4096)
		for i := range vals {
			vals[i] = int32(v)
		}
		return vals, r.pos, nil
	}
	bits := uint(header >> 1)
	if bits == 0 || bits > 16 {
		return nil, 0, fmt.Errorf("bad paletted header %#x", header)
	}
	perWord := int(32 / bits)
	wordCount := (4096 + perWord - 1) / perWord
	if r.pos+wordCount*4 > len(data) {
		return nil, 0, fmt.Errorf("paletted words truncated bits=%d", bits)
	}
	words := make([]uint32, wordCount)
	for i := range words {
		words[i] = uint32(data[r.pos]) | uint32(data[r.pos+1])<<8 |
			uint32(data[r.pos+2])<<16 | uint32(data[r.pos+3])<<24
		r.pos += 4
	}
	palLen, ok := r.varint()
	if !ok || palLen < 0 || palLen > 4096 {
		return nil, 0, fmt.Errorf("bad palette length %d", palLen)
	}
	palette := make([]int32, palLen)
	for i := range palette {
		v, ok := r.varint()
		if !ok {
			return nil, 0, fmt.Errorf("palette truncated")
		}
		palette[i] = int32(v)
	}
	vals := make([]int32, 4096)
	mask := uint32(1<<bits - 1)
	idx := 0
	for _, w := range words {
		for j := 0; j < perWord && idx < 4096; j++ {
			pi := (w >> (uint(j) * bits)) & mask
			if int(pi) >= len(palette) {
				return nil, 0, fmt.Errorf("palette index %d >= %d", pi, len(palette))
			}
			vals[idx] = palette[pi]
			idx++
		}
	}
	return vals, r.pos, nil
}

// --- post-spawn packet observation ---

func (g *gfxState) entity(id uint64, typ string, pos mgl32.Vec3) *gfxEntity {
	e, ok := g.entities[id]
	if !ok {
		e = &gfxEntity{id: id, metadata: map[uint32]any{}, attrs: map[string]float32{}, seenAt: time.Now()}
		g.entities[id] = e
	}
	if typ != "" {
		e.typ = typ
	}
	e.pos = pos
	e.lastAt = time.Now()
	return e
}

func (g *gfxState) mergeMetadata(e *gfxEntity, md map[uint32]any) {
	for k, v := range md {
		e.metadata[k] = v
		g.metadataKeys[k]++
		if k == protocol.EntityDataKeySwell {
			if n, ok := toInt32(v); ok && n > g.maxSwell {
				g.maxSwell = n
			}
		}
		if k == protocol.EntityDataKeyUsingItem {
			if n, ok := toInt32(v); ok && n != 0 {
				g.usingItemSeen = true
			}
		}
		if k == protocol.EntityDataKeyFlags {
			if n, ok := toInt64(v); ok && n&(1<<protocol.EntityDataFlagUsingItem) != 0 {
				g.usingItemSeen = true
			}
		}
	}
}

func toInt32(v any) (int32, bool) {
	switch n := v.(type) {
	case int32:
		return n, true
	case int64:
		return int32(n), true
	case int:
		return int32(n), true
	case float32:
		return int32(n), true
	}
	return 0, false
}

func toInt64(v any) (int64, bool) {
	switch n := v.(type) {
	case int64:
		return n, true
	case int32:
		return int64(n), true
	case int:
		return int64(n), true
	}
	return 0, false
}

// observeGfx is called from observe() with st.mu held; it takes
// gfx.mu (lock order st -> gfx everywhere).
func observeGfx(st *state, pk packet.Packet) {
	g := st.gfx
	g.mu.Lock()
	defer g.mu.Unlock()
	if !g.enabled {
		return
	}
	switch p := pk.(type) {
	case *packet.AddActor:
		if p.EntityType == "minecraft:arrow" {
			g.arrowSeen++
		}
		if p.EntityType == "minecraft:tnt" {
			g.primedTNT++
		}
		e := g.entity(p.EntityRuntimeID, p.EntityType, p.Position)
		e.vel, e.yaw = p.Velocity, p.Yaw
		g.mergeMetadata(e, p.EntityMetadata)
		for _, a := range p.Attributes {
			e.attrs[a.Name] = a.Value
		}
	case *packet.AddPlayer:
		e := g.entity(p.EntityRuntimeID, "minecraft:player:"+p.Username, p.Position)
		e.vel, e.yaw = p.Velocity, p.Yaw
		g.mergeMetadata(e, p.EntityMetadata)
	case *packet.AddItemActor:
		e := g.entity(p.EntityRuntimeID, "minecraft:item", p.Position)
		e.vel = p.Velocity
		g.mergeMetadata(e, p.EntityMetadata)
	case *packet.MoveActorAbsolute:
		if e, ok := g.entities[p.EntityRuntimeID]; ok {
			e.pos, e.yaw, e.lastAt = p.Position, p.Rotation[1], time.Now()
			e.moves++
		}
	case *packet.MovePlayer:
		g.playerPos = mgl32.Vec3{p.Position[0], p.Position[1] - 1.621, p.Position[2]}
		g.playerYaw, g.playerPitch = p.Yaw, p.Pitch
	case *packet.RemoveActor:
		if e, ok := g.entities[uint64(p.EntityUniqueID)]; ok {
			e.dead = true
		}
	case *packet.SetActorData:
		g.setActorData++
		e := g.entity(p.EntityRuntimeID, "", mgl32.Vec3{})
		if e.typ == "" {
			// Metadata for an actor we never saw added (e.g. self).
			e.pos = g.playerPos
		}
		g.mergeMetadata(e, p.EntityMetadata)
	case *packet.Animate:
		g.animate[p.ActionType]++
	case *packet.AnimateEntity:
		g.animateEntity++
	case *packet.ActorEvent:
		g.actorEvents[p.EventType]++
		if p.EventType == packet.ActorEventDeath || p.EventType == packet.ActorEventInstantDeath {
			if e, ok := g.entities[p.EntityRuntimeID]; ok {
				e.dead = true
			}
		}
	case *packet.LevelEvent:
		g.levelEvents[p.EventType]++
		if p.EventType == packet.LevelEventParticlesExplosion ||
			p.EventType == packet.LevelEventParticlesBlockExplosion {
			g.explosions = append(g.explosions, fmt.Sprintf("LevelEvent %d at %.1f,%.1f,%.1f",
				p.EventType, p.Position[0], p.Position[1], p.Position[2]))
		}
	case *packet.LevelSoundEvent:
		g.levelSounds[p.SoundType]++
	case *packet.PlaySound:
		g.playSounds[p.SoundName]++
		if strings.Contains(p.SoundName, "explode") {
			g.explosions = append(g.explosions, "PlaySound "+p.SoundName)
		}
	case *packet.SpawnParticleEffect:
		g.particles[p.ParticleName]++
		if strings.Contains(p.ParticleName, "explosion") {
			g.explosions = append(g.explosions, "Particle "+p.ParticleName)
		}
	case *packet.UpdateBlock:
		g.applyBlockUpdate(p.Position, int32(p.NewBlockRuntimeID), p.Layer)
	case *packet.UpdateBlockSynced:
		g.applyBlockUpdate(p.Position, int32(p.NewBlockRuntimeID), p.Layer)
	case *packet.BlockActorData:
		keys := make([]string, 0, len(p.NBTData))
		for k := range p.NBTData {
			keys = append(keys, k)
		}
		sort.Strings(keys)
		g.blockEnts[[4]int32{g.dimension, p.Position[0], p.Position[1], p.Position[2]}] =
			strings.Join(keys, ",")
	case *packet.SetHealth:
		g.health = float32(p.Health)
		g.attrs["minecraft:health"] = float32(p.Health)
	case *packet.UpdateAttributes:
		for _, a := range p.Attributes {
			g.attrs[a.Name] = a.Value
			if a.Name == "minecraft:health" {
				g.health = a.Value
			}
		}
		if e, ok := g.entities[p.EntityRuntimeID]; ok {
			for _, a := range p.Attributes {
				e.attrs[a.Name] = a.Value
			}
		}
	case *packet.MobEffect:
		g.effects = append(g.effects, fmt.Sprintf("effect=%d op=%d amp=%d dur=%d",
			p.EffectType, p.Operation, p.Amplifier, p.Duration))
	case *packet.SetPlayerGameType:
		g.gamemode = p.GameType
		g.gamemodeChanges = append(g.gamemodeChanges, p.GameType)
	case *packet.UpdateAbilities:
		g.abilities++
	case *packet.SetTime:
		g.worldTime = p.Time
	case *packet.SetTitle:
		if p.Text != "" {
			g.title = p.Text
		}
	case *packet.BossEvent:
		g.boss = fmt.Sprintf("%s %.0f%%", p.BossBarTitle, p.HealthPercentage*100)
	case *packet.ChangeDimension:
		g.dimension = p.Dimension
		g.dimChanges = append(g.dimChanges, p.Dimension)
		g.playerPos = p.Position
		// Entities of the old dimension are gone client-side.
		for _, e := range g.entities {
			e.dead = true
		}
	case *packet.Respawn:
		g.respawnStates = append(g.respawnStates, p.State)
		if p.State == packet.RespawnStateReadyToSpawn {
			g.playerPos = p.Position
		}
	}
}

func (g *gfxState) applyBlockUpdate(pos protocol.BlockPos, hash int32, layer uint32) {
	if layer != 0 {
		return
	}
	key := [4]int32{g.dimension, pos[0], pos[1], pos[2]}
	sk := [3]int32{g.dimension, pos[0], pos[2]}
	if g.isAir(hash) {
		delete(g.blocks, key)
		if cur, ok := g.surface[sk]; ok && cur.y == pos[1] {
			// Rescan the column.
			delete(g.surface, sk)
			for y := int32(320); y >= -64; y-- {
				if h, ok := g.blocks[[4]int32{g.dimension, pos[0], y, pos[2]}]; ok {
					g.surface[sk] = gfxSurface{y: y, hash: h}
					break
				}
			}
		}
		return
	}
	if _, existed := g.blocks[key]; !existed {
		ck := [3]int32{g.dimension, pos[0] >> 4, pos[2] >> 4}
		g.chunkBlocks[ck] = append(g.chunkBlocks[ck], key)
	}
	g.blocks[key] = hash
	if _, ok := g.registry[hash]; !ok {
		g.unknownHash[hash]++
	}
	if cur, ok := g.surface[sk]; !ok || pos[1] >= cur.y {
		g.surface[sk] = gfxSurface{y: pos[1], hash: hash}
	}
}

// --- scenario ---

func (r *stepRunner) gfxCheck(name string, ok bool, detail string) {
	status := "PASS"
	if !ok {
		status = "FAIL"
	}
	fmt.Printf("GFXCHECK %s %s (%s)\n", status, name, detail)
	g := r.st.gfx
	g.mu.Lock()
	g.checks = append(g.checks, assertion{name, ok, detail})
	g.mu.Unlock()
}

func (r *stepRunner) gfxWait(desc string, timeout time.Duration, cond func(*gfxState) bool) bool {
	deadline := time.Now().Add(timeout)
	for time.Now().Before(deadline) {
		r.st.gfx.mu.Lock()
		ok := cond(r.st.gfx)
		r.st.gfx.mu.Unlock()
		if ok {
			return true
		}
		time.Sleep(100 * time.Millisecond)
	}
	fmt.Println("GFX WAIT TIMEOUT:", desc)
	return false
}

func (r *stepRunner) stageEnabled(id string) bool {
	g := r.st.gfx
	g.mu.Lock()
	defer g.mu.Unlock()
	return g.only == nil || g.only[id]
}

func (r *stepRunner) syncPosFromGfx() {
	r.st.gfx.mu.Lock()
	r.pos = r.st.gfx.playerPos
	r.st.gfx.mu.Unlock()
}

// graphicalScenario drives every system EXBY listed, snapshotting
// each stage. Needs op + throwaway world like full/phase2.
func (r *stepRunner) graphicalScenario() {
	defer func() {
		r.st.gfx.doneOnce.Do(func() { close(r.st.gfx.done) })
	}()
	bx := int(math.Floor(float64(r.pos[0])))
	by := int(math.Floor(float64(r.pos[1])))
	bz := int(math.Floor(float64(r.pos[2])))
	sb := func(x, y, z int, block string) string {
		return fmt.Sprintf("/setblock %d %d %d %s", x, y, z, block)
	}

	// 1. Join + surface (chunks were captured pre-spawn).
	time.Sleep(1500 * time.Millisecond)
	r.snapshot("01-spawn")
	r.st.gfx.mu.Lock()
	g := r.st.gfx
	joinChunks := len(g.chunks)
	joinBlocks := len(g.blocks)
	unknown := len(g.unknownHash)
	chunkErrs := len(g.chunkErrs)
	surf, surfOK := g.surface[[3]int32{0, int32(bx), int32(bz)}]
	surfName := ""
	if surfOK {
		surfName = g.blockName(surf.hash)
	}
	biome, biomeOK := g.biomes[[3]int32{0, int32(bx), int32(bz)}]
	g.mu.Unlock()
	r.gfxCheck("join-chunks-decoded", joinChunks >= 9,
		fmt.Sprintf("chunks=%d blocks=%d chunkErrs=%d", joinChunks, joinBlocks, chunkErrs))
	r.gfxCheck("surface-at-spawn", surfOK && surfName != "minecraft:air",
		fmt.Sprintf("surface %s y=%d biome=%d known=%v", surfName, surf.y, biome, biomeOK))
	r.gfxCheck("block-hashes-known", unknown <= 20,
		fmt.Sprintf("unknown distinct hashes=%d (registry states=%d)", unknown, len(g.registry)))

	// Chat/list/TPS early, while heavy packets still stagger in.
	r.cmd("/gamemode survival")
	r.cmd("/time set day")
	r.cmd("/tps")
	// Wait for CraftingData (spawn+12s) before crafting checks.
	craftReady := r.waitFor("CraftingData", 20*time.Second, func(st *state) bool {
		return st.craftingRecipes > 0 && st.creativeItems > 0
	})
	r.gfxCheck("heavy-join-packets", craftReady,
		"AvailableCommands/CreativeContent/CraftingData decoded (order/gaps asserted globally)")

	// Skin relayed back (custom skin sent at login). It arrives
	// with the staggered PlayerList (~spawn+9s on this build), so
	// check after the heavy-packet wait, not at spawn.
	skinOK := r.waitFor("skin relay", 6*time.Second, func(st *state) bool {
		for _, o := range st.skinObs {
			if len(o.skin.SkinData) == 64*64*4 {
				return true
			}
		}
		return false
	})
	r.gfxCheck("skin-relayed", skinOK, "PlayerList/PlayerSkin with 64x64 pixels (see 02-chest-skin.png)")

	if r.stageEnabled("survival") {
		r.survivalStage(bx, by, bz)
	}
	if r.stageEnabled("chest") {
		// 2. Chest: place, BlockActorData, open, snapshot, close.
		r.cmd(sb(bx+1, by, bz, "chest"))
		time.Sleep(700 * time.Millisecond)
		chestPos := protocol.BlockPos{int32(bx + 1), int32(by), int32(bz)}
		r.useItem(protocol.UseItemActionClickBlock, chestPos, 1)
		chestOpened := r.waitFor("chest ContainerOpen", 4*time.Second, func(st *state) bool {
			for _, o := range st.containerOpens {
				if o.pos == chestPos {
					return true
				}
			}
			return false
		})
		time.Sleep(500 * time.Millisecond)
		r.snapshot("02-chest")
		r.st.gfx.mu.Lock()
		_, beOK := r.st.gfx.blockEnts[[4]int32{0, chestPos[0], chestPos[1], chestPos[2]}]
		beCount := len(r.st.gfx.blockEnts)
		r.st.gfx.mu.Unlock()
		r.st.mu.Lock()
		var chestEntity int64 = 999
		for _, o := range r.st.containerOpens {
			if o.pos == chestPos {
				chestEntity = o.entityID
			}
		}
		r.st.mu.Unlock()
		r.gfxCheck("chest-open", chestOpened && chestEntity == -1,
			fmt.Sprintf("ContainerOpen pos=%v entity=%d want -1", chestPos, chestEntity))
		r.gfxCheck("chest-block-actor-data", beOK,
			fmt.Sprintf("BlockActorData at chest=%v total block entities=%d", beOK, beCount))
		r.st.mu.Lock()
		var chestWindow byte
		for _, o := range r.st.containerOpens {
			if o.pos == chestPos {
				chestWindow = o.windowID
			}
		}
		r.st.mu.Unlock()
		chestSlots, chestFilled, chestItems := r.gridSummary(chestWindow)
		r.gfxCheck("chest-placed-empty", chestFilled == 0,
			fmt.Sprintf("slots=%d filled=%d items=[%s] (player-placed chest must be empty, no structure loot)", chestSlots, chestFilled, chestItems))
		r.closeLastContainer()

	}
	if r.stageEnabled("containers") {
		r.containersStage(bx, by, bz)
	}
	if r.stageEnabled("crafting") {
		// 3. Crafting: real 2x2 transaction (log -> planks preview -> take).
		r.cmd("/clear " + r.name)
		r.cmd("/give " + r.name + " oak_log 4")
		time.Sleep(700 * time.Millisecond)
		opensBefore := 0
		r.st.mu.Lock()
		opensBefore = len(r.st.containerOpens)
		r.st.mu.Unlock()
		_ = r.conn.WritePacket(&packet.Interact{
			ActionType:            packet.InteractActionOpenInventory,
			TargetEntityRuntimeID: r.selfID,
		})
		invOpened := r.waitFor("inventory open", 4*time.Second, func(st *state) bool {
			return len(st.containerOpens) > opensBefore
		})
		logSlot, _, logID, haveLog := r.invSlot("minecraft:oak_log", 1)
		craftOK := false
		if haveLog {
			resp := r.sendRequest("gfx 2x2 place log",
				moveAction(1, slotInfo(cCombined, logSlot, logID), slotInfo(cCraftIn, 28, 0)))
			preview := r.waitPreview("minecraft:oak_planks", 4)
			r.snapshot("03-crafting")
			resp2 := r.sendRequest("gfx 2x2 take output",
				moveAction(4, slotInfo(cCraftOut, 0, 0), slotInfo(cCursor, 0, 0)))
			dst, _ := r.emptyInvSlot()
			r.sendRequest("gfx cursor to inventory",
				moveAction(4, slotInfo(cCursor, 0, 0), slotInfo(cCombined, dst, 0)))
			craftOK = resp != nil && resp.status == 0 && preview &&
				resp2 != nil && resp2.status == 0
		}
		r.gfxCheck("crafting-2x2", invOpened && haveLog && craftOK,
			fmt.Sprintf("invOpened=%v haveLog=%v craftOK=%v", invOpened, haveLog, craftOK))
		r.closeLastContainer()

	}
	if r.stageEnabled("furnace") {
		r.furnaceStage(bx, by, bz)
	}
	if r.stageEnabled("enchant") {
		r.enchantStage(bx, by, bz)
	}
	if r.stageEnabled("creative") {
		// 4. Creative toggle + CreativeContent already decoded.
		r.cmd("/gamemode creative")
		creativeOK := r.gfxWait("gamemode creative", 4*time.Second, func(g *gfxState) bool {
			return g.gamemode == 1
		})
		r.snapshot("04-creative")
		r.st.mu.Lock()
		creativeItems := r.st.creativeItems
		r.st.mu.Unlock()
		r.gfxCheck("creative-mode", creativeOK && creativeItems > 0,
			fmt.Sprintf("SetPlayerGameType=1 seen=%v CreativeContent items=%d", creativeOK, creativeItems))
		r.cmd("/gamemode survival")
		r.gfxWait("gamemode survival", 4*time.Second, func(g *gfxState) bool { return g.gamemode == 0 })

	}
	if r.stageEnabled("mob") {
		// 5. Mobs + animation metadata: pig death/loot, skeleton bow,
		// creeper swell. Survival so hostiles engage.
		r.cmd(fmt.Sprintf("/summon pig %d %d %d", bx+1, by, bz+1))
		time.Sleep(1200 * time.Millisecond)
		r.attack("minecraft:pig", 15, true)
		time.Sleep(1500 * time.Millisecond)
		r.st.mu.Lock()
		pigDead := r.st.deathEvents["minecraft:pig"] > 0 || r.st.removedTypes["minecraft:pig"] > 0
		pigLoot := r.st.addItems > r.st.pigSummonedItems
		r.st.mu.Unlock()
		r.gfxCheck("mob-pig-death-loot", pigDead && pigLoot,
			fmt.Sprintf("dead=%v loot=%v", pigDead, pigLoot))

		r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, bx, by, bz))
		r.pos = mgl32.Vec3{float32(bx) + 0.5, float32(by), float32(bz) + 0.5}
		time.Sleep(600 * time.Millisecond)
		r.cmd("/time set night") // skeletons burn/flee in daylight
		// Clear a corridor + platform so the skeleton has line of
		// sight (spawn was in a tree canopy on the first run).
		r.cmd(fmt.Sprintf("/fill %d %d %d %d %d %d stone", bx+4, by-1, bz-2, bx+12, by-1, bz+2))
		r.cmd(fmt.Sprintf("/fill %d %d %d %d %d %d air", bx, by+1, bz-1, bx+12, by+3, bz+1))
		time.Sleep(600 * time.Millisecond)
		r.cmd(fmt.Sprintf("/summon skeleton %d %d %d", bx+9, by, bz))
		skelOK := r.gfxWait("skeleton bow/arrow", 9*time.Second, func(g *gfxState) bool {
			return g.usingItemSeen || g.arrowSeen > 0
		})
		r.snapshot("05-mob")
		r.st.gfx.mu.Lock()
		animDetail := fmt.Sprintf("animate=%v actorEvents=%v setActorData=%d metadataKeys=%d usingItem=%v",
			r.st.gfx.animate, r.st.gfx.actorEvents, r.st.gfx.setActorData,
			len(r.st.gfx.metadataKeys), r.st.gfx.usingItemSeen)
		r.st.gfx.mu.Unlock()
		r.gfxCheck("mob-skeleton-bow-metadata", skelOK, animDetail)
		r.cmd("/kill @e[type=skeleton]")
		r.cmd("/time set day")
		time.Sleep(500 * time.Millisecond)

		r.cmd(fmt.Sprintf("/summon creeper %d %d %d", bx+3, by, bz))
		swellOK := r.gfxWait("creeper swell", 5*time.Second, func(g *gfxState) bool {
			return g.maxSwell > 0
		})
		// Get clear before the fuse ends, whatever the swell result.
		r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, bx+40, by+10, bz))
		r.pos = mgl32.Vec3{float32(bx+40) + 0.5, float32(by + 10), float32(bz) + 0.5}
		time.Sleep(2500 * time.Millisecond)
		r.st.gfx.mu.Lock()
		maxSwell := r.st.gfx.maxSwell
		r.st.gfx.mu.Unlock()
		r.gfxCheck("mob-creeper-swell-metadata", swellOK,
			fmt.Sprintf("max swell metadata (key19)=%d; visual grow/flash NOT verified headlessly", maxSwell))
		r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, bx, by, bz))
		r.pos = mgl32.Vec3{float32(bx) + 0.5, float32(by), float32(bz) + 0.5}
		time.Sleep(800 * time.Millisecond)

	}
	if r.stageEnabled("species") {
		r.speciesStage(bx, by, bz)
	}
	if r.stageEnabled("redstone") {
		r.redstoneStage(bx, by, bz)
	}
	if r.stageEnabled("village") {
		// 6. Village: locate, teleport, chunks + villagers/blocks.
		r.cmd("/locate structure village")
		time.Sleep(1500 * time.Millisecond)
		r.st.mu.Lock()
		chunksBefore := r.st.levelChunks
		villagersBefore := r.st.actorSeen["minecraft:villager"]
		r.st.mu.Unlock()
		r.tpToLocate()
		time.Sleep(7000 * time.Millisecond)
		r.syncPosFromGfx()
		// Land on the village surface for a readable FPV (locate
		// origin can be high above the houses; no auth-input =
		// no gravity fall in this client).
		r.st.gfx.mu.Lock()
		vx, vz := int32(math.Floor(float64(r.pos[0]))), int32(math.Floor(float64(r.pos[2])))
		vsurf, vok := r.st.gfx.surface[[3]int32{0, vx, vz}]
		r.st.gfx.mu.Unlock()
		if vok {
			r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, vx, vsurf.y+2, vz))
			r.pos = mgl32.Vec3{float32(vx) + 0.5, float32(vsurf.y + 2), float32(vz) + 0.5}
			time.Sleep(2500 * time.Millisecond)
			r.syncPosFromGfx()
		}
		r.snapshot("06-village")
		r.st.mu.Lock()
		locateOK := false
		for _, o := range r.st.cmdOutputs {
			if m := locateRe.FindStringSubmatch(o); m != nil && m[1] == "village" {
				locateOK = true
			}
		}
		villageChunks := r.st.levelChunks - chunksBefore
		villagers := r.st.actorSeen["minecraft:villager"] - villagersBefore
		r.st.mu.Unlock()
		villageBlocks := r.countBlocksNear(r.pos, 48, []string{
			"oak_planks", "cobblestone", "oak_door", "bed", "composter",
			"oak_fence", "torch", "grass_path", "bell", "hay_block"})
		r.gfxCheck("village-locate-teleport", locateOK && villageChunks >= 9,
			fmt.Sprintf("locate=%v newChunks=%d", locateOK, villageChunks))
		r.gfxCheck("village-content", villagers > 0 || villageBlocks >= 20,
			fmt.Sprintf("villager AddActor=%d village-ish blocks within 48=%d (see 06-village-top.png)",
				villagers, villageBlocks))

	}
	if r.stageEnabled("structures") {
		r.structuresStage(bx, by, bz)
	}
	if r.stageEnabled("dimension") {
		// 7. Dimensions: nether, end, back. Heavy packets must not
		// black-screen the real client; here we assert ChangeDimension
		// + decoded chunks per dimension + snapshot each.
		for _, dim := range []struct {
			name string
			id   int32
		}{
			{"nether", 1}, {"the_end", 2}, {"overworld", 0},
		} {
			r.st.gfx.mu.Lock()
			before := r.st.gfx.chunkCount[dim.id]
			r.st.gfx.mu.Unlock()
			dimStart := time.Now()
			r.cmd("/dimension " + dim.name)
			ok := r.gfxWait("dimension "+dim.name, 40*time.Second, func(g *gfxState) bool {
				return g.dimension == dim.id && g.chunkCount[dim.id]-before >= 4
			})
			dimLatency := time.Since(dimStart)
			time.Sleep(3000 * time.Millisecond) // entities/HUD settle
			r.syncPosFromGfx()
			r.snapshot("07-dimension-" + dim.name)
			r.st.gfx.mu.Lock()
			got := r.st.gfx.chunkCount[dim.id] - before
			changes := append([]int32(nil), r.st.gfx.dimChanges...)
			r.st.gfx.mu.Unlock()
			r.gfxCheck("dimension-"+dim.name, ok,
				fmt.Sprintf("ChangeDimension sequence=%v newChunks dim%d=%d latency=%s", changes, dim.id, got, dimLatency.Round(time.Millisecond)))
		}
		r.syncPosFromGfx()
		bx = int(math.Floor(float64(r.pos[0])))
		by = int(math.Floor(float64(r.pos[1])))
		bz = int(math.Floor(float64(r.pos[2])))

	}
	if r.stageEnabled("portal") {
		r.portalStage(bx, by, bz)
	}
	if r.stageEnabled("tnt") {
		// 8. TNT: place + lever ignite in creative (no death), assert
		// explosion event/sound/particle or block gone + crater change.
		r.cmd("/gamemode creative")
		r.gfxWait("creative for tnt", 4*time.Second, func(g *gfxState) bool { return g.gamemode == 1 })
		tntPos := protocol.BlockPos{int32(bx + 3), int32(by), int32(bz)}
		r.cmd(sb(bx+3, by-1, bz, "stone"))
		r.cmd(sb(bx+3, by-1, bz+1, "stone"))
		r.cmd(sb(bx+3, by, bz, "tnt"))
		r.cmd(sb(bx+3, by, bz+1, "tnt"))
		r.cmd(sb(bx+4, by, bz, "lever"))
		time.Sleep(800 * time.Millisecond)
		r.snapshot("08-tnt-before")
		r.st.gfx.mu.Lock()
		explBefore := len(r.st.gfx.explosions)
		primedBefore := r.st.gfx.primedTNT
		tntDim := r.st.gfx.dimension
		r.st.gfx.mu.Unlock()
		r.useItem(protocol.UseItemActionClickBlock,
			protocol.BlockPos{int32(bx + 4), int32(by), int32(bz)}, 1)
		tntOK := r.gfxWait("tnt explosion (lever)", 5*time.Second, func(g *gfxState) bool {
			if g.dimension != tntDim {
				return false // dimension hop mid-test invalidates it
			}
			_, stillThere := g.blocks[[4]int32{tntDim, tntPos[0], tntPos[1], tntPos[2]}]
			return !stillThere && (len(g.explosions) > explBefore || g.primedTNT > primedBefore)
		})
		tntHow := "lever"
		if !tntOK {
			tntHow = "redstone_block (lever did not prime)"
			r.cmd(sb(bx+4, by, bz, "redstone_block"))
			tntOK = r.gfxWait("tnt explosion (redstone block)", 7*time.Second, func(g *gfxState) bool {
				if g.dimension != tntDim {
					return false
				}
				_, stillThere := g.blocks[[4]int32{tntDim, tntPos[0], tntPos[1], tntPos[2]}]
				return !stillThere && (len(g.explosions) > explBefore || g.primedTNT > primedBefore)
			})
		}
		time.Sleep(800 * time.Millisecond)
		r.snapshot("09-tnt-after")
		r.st.gfx.mu.Lock()
		expl := append([]string(nil), r.st.gfx.explosions...)
		_, tntStill := r.st.gfx.blocks[[4]int32{tntDim, tntPos[0], tntPos[1], tntPos[2]}]
		r.st.gfx.mu.Unlock()
		r.st.gfx.mu.Lock()
		primed := r.st.gfx.primedTNT - primedBefore
		r.st.gfx.mu.Unlock()
		chainName, _, chainPresent := r.blockAt(bx+3, by, bz+1)
		r.gfxCheck("tnt-chain", primed >= 2 && !chainPresent,
			fmt.Sprintf("primedTntEntities=%d secondTntBlock=%s present=%v (adjacent TNT must chain-prime)", primed, chainName, chainPresent))
		r.gfxCheck("tnt-explosion", tntOK && !tntStill,
			fmt.Sprintf("ignition=%s explosion signals=%v primedTntEntities=%d tnt block still present=%v dim=%d; explosion animation NOT verified headlessly",
				tntHow, expl, primed, tntStill, tntDim))

	}
	if r.stageEnabled("respawn") {
		// 9. Death/respawn (exact phone flow, reused).
		r.cmd("/gamemode survival")
		r.gfxWait("survival for respawn", 4*time.Second, func(g *gfxState) bool { return g.gamemode == 0 })
		r.cmd("/give @s diamond 1")
		time.Sleep(500 * time.Millisecond)
		r.deathRespawn()
		r.st.gfx.mu.Lock()
		respawnSeen := len(r.st.gfx.respawnStates) > 0
		r.st.gfx.mu.Unlock()
		if !respawnSeen {
			fmt.Println("GFX respawn: no Respawn packet on first /kill, retrying once")
			time.Sleep(1500 * time.Millisecond)
			r.deathRespawn()
		}
		time.Sleep(1200 * time.Millisecond)
		r.syncPosFromGfx()
		r.snapshot("10-respawn")
		r.st.gfx.mu.Lock()
		respStates := append([]byte(nil), r.st.gfx.respawnStates...)
		health := r.st.gfx.health
		r.st.gfx.mu.Unlock()
		r.gfxCheck("respawn-flow", len(respStates) >= 2 && health == 20,
			fmt.Sprintf("server Respawn states=%v health after=%v", respStates, health))

	}
	if r.stageEnabled("multiplayer") {
		r.multiplayerStage(bx, by, bz)
	}
	if r.stageEnabled("tps") {
		// 10. TPS + final snapshot + chat alive.
		r.cmd("/tps")
		r.cmd("/mspt")
		time.Sleep(1200 * time.Millisecond)
		r.snapshot("11-final")
		tps, tpsDetail := r.parseTPS()
		r.gfxCheck("tps-reported", tps > 0, tpsDetail)
		r.gfxCheck("tps-healthy", tps >= 10,
			fmt.Sprintf("parsed TPS=%.2f (threshold 10; parallel build load can depress this)", tps))

	}
	// Animation-metadata summary across the whole run.
	r.st.gfx.mu.Lock()
	g = r.st.gfx
	animTotal := 0
	for _, n := range g.animate {
		animTotal += n
	}
	summary := fmt.Sprintf("Animate=%d AnimateEntity=%d ActorEvents=%v LevelEvents=%d kinds LevelSounds=%d kinds PlaySounds=%d kinds Particles=%d kinds SetActorData=%d metadataKeys=%d",
		animTotal, g.animateEntity, g.actorEvents, len(g.levelEvents),
		len(g.levelSounds), len(g.playSounds), len(g.particles),
		g.setActorData, len(g.metadataKeys))
	g.mu.Unlock()
	r.gfxCheck("animation-metadata-present", animTotal+len(g.actorEvents)+g.setActorData > 0, summary)
	fmt.Println("GRAPHICAL SCENARIO DONE")
}

func (r *stepRunner) closeLastContainer() {
	r.st.mu.Lock()
	last := r.st.lastContainer
	r.st.mu.Unlock()
	if last != nil {
		_ = r.conn.WritePacket(&packet.ContainerClose{
			WindowID: last.windowID, ContainerType: last.typ,
		})
		time.Sleep(500 * time.Millisecond)
	}
}

func (r *stepRunner) countBlocksNear(pos mgl32.Vec3, radius int, substrings []string) int {
	g := r.st.gfx
	g.mu.Lock()
	defer g.mu.Unlock()
	n := 0
	cx, cy, cz := int32(math.Floor(float64(pos[0]))), int32(math.Floor(float64(pos[1]))), int32(math.Floor(float64(pos[2])))
	for ccx := (cx - int32(radius)) >> 4; ccx <= (cx+int32(radius))>>4; ccx++ {
		for ccz := (cz - int32(radius)) >> 4; ccz <= (cz+int32(radius))>>4; ccz++ {
			for _, key := range g.chunkBlocks[[3]int32{g.dimension, ccx, ccz}] {
				if abs32(key[1]-cx) > int32(radius) || abs32(key[3]-cz) > int32(radius) || abs32(key[2]-cy) > 24 {
					continue
				}
				name := g.blockName(g.blocks[key])
				for _, sub := range substrings {
					if strings.Contains(name, sub) {
						n++
						break
					}
				}
			}
		}
	}
	return n
}

func abs32(v int32) int32 {
	if v < 0 {
		return -v
	}
	return v
}

var (
	tpsValueRe  = regexp.MustCompile(`(?i)TPS[^:]*:\s*([0-9]+(?:\.[0-9]+)?)`)
	msptValueRe = regexp.MustCompile(`(?i)MSPT\s*([0-9]+(?:\.[0-9]+)?)\s*ms`)
)

func (r *stepRunner) parseTPS() (float64, string) {
	r.st.mu.Lock()
	outs := append([]string(nil), r.st.cmdOutputs...)
	r.st.mu.Unlock()
	tps, mspt := 0.0, 0.0
	var lines []string
	for _, o := range outs {
		low := strings.ToLower(o)
		if !strings.Contains(low, "tps") && !strings.Contains(low, "mspt") {
			continue
		}
		lines = append(lines, o)
		if m := tpsValueRe.FindStringSubmatch(o); m != nil {
			tps, _ = strconv.ParseFloat(m[1], 64)
		}
		if m := msptValueRe.FindStringSubmatch(o); m != nil {
			mspt, _ = strconv.ParseFloat(m[1], 64)
		}
	}
	if tps == 0 && mspt > 0 {
		tps = 1000.0 / mspt
		if tps > 20 {
			tps = 20
		}
	}
	return tps, fmt.Sprintf("TPS=%.2f MSPT=%.2fms outputs=%q", tps, mspt, lines)
}

func assertGraphical(st *state, add func(string, bool, string)) {
	g := st.gfx
	g.mu.Lock()
	defer g.mu.Unlock()
	wantSnapshots := 8
	if g.only != nil && len(g.only)+1 < wantSnapshots {
		wantSnapshots = len(g.only) + 1 // subset run: spawn + per-stage
	}
	add("gfx-snapshots", len(g.snapshots) >= wantSnapshots,
		fmt.Sprintf("snapshots=%d want>=%d out=%s", len(g.snapshots), wantSnapshots, g.outDir))
	add("gfx-chunk-decode-errors", len(g.chunkErrs) == 0,
		fmt.Sprintf("errors=%v", g.chunkErrs))
	add("gfx-registry-loaded", len(g.registry) > 1000,
		fmt.Sprintf("registry=%s states=%d", g.registryPath, len(g.registry)))
	for _, c := range g.checks {
		add("gfx:"+c.name, c.ok, c.detail)
	}
	if len(g.checks) == 0 {
		add("gfx:checks-ran", false, "no graphical checks recorded")
	}
}

// writeGfxReport dumps report.json + summary.txt into the out dir.
func writeGfxReport(st *state, asserts []assertion, counts map[uint32]int) {
	g := st.gfx
	g.mu.Lock()
	defer g.mu.Unlock()
	if !g.enabled {
		return
	}
	type checkJSON struct {
		Name   string `json:"name"`
		OK     bool   `json:"ok"`
		Detail string `json:"detail"`
	}
	report := map[string]any{
		"honest_limits": []string{
			"Headless packet-level client, NOT the real Bedrock renderer",
			"Vanilla block textures only iff local bedrock-samples pack loaded (see resource_pack); no vanilla models/animations/lighting/client physics",
			"Block colours are a hand palette by name; FPV is a voxel raycast",
			"Animation checks assert metadata/events, not visual animation",
			"Phone test remains ground truth",
		},
		"out_dir":                 g.outDir,
		"registry":                g.registryPath,
		"resource_pack":           g.textureDir,
		"textures_loaded":         g.textures != nil,
		"registry_states":         len(g.registry),
		"chunks_by_dim":           g.chunkCount,
		"chunks_decoded":          len(g.chunks),
		"blocks_non_air":          len(g.blocks),
		"subchunks":               g.subChunks,
		"chunk_bytes":             g.chunkBytes,
		"block_entity_tail_bytes": g.tailBytes,
		"block_entities":          len(g.blockEnts),
		"unknown_hashes":          len(g.unknownHash),
		"chunk_errors":            g.chunkErrs,
		"entities_seen":           len(g.entities),
		"animate":                 g.animate,
		"actor_events":            g.actorEvents,
		"level_event_kinds":       len(g.levelEvents),
		"play_sound_kinds":        len(g.playSounds),
		"particle_kinds":          len(g.particles),
		"set_actor_data":          g.setActorData,
		"metadata_keys":           len(g.metadataKeys),
		"max_creeper_swell":       g.maxSwell,
		"explosions":              g.explosions,
		"dimension_changes":       g.dimChanges,
		"gamemode_changes":        g.gamemodeChanges,
		"respawn_states":          g.respawnStates,
		"snapshots":               g.snapshots,
		"packet_counts":           counts,
	}
	pct, mcounts, mtotal := gfxCoverage()
	report["matrix_coverage_pct"] = pct
	report["matrix_counts"] = mcounts
	report["matrix_total"] = mtotal
	var checks []checkJSON
	var summary strings.Builder
	summary.WriteString("velors graphical headless client QA\n")
	summary.WriteString("NOT the real Bedrock renderer: no vanilla models/animations/lighting (local vanilla textures only if a pack is present). Phone = ground truth.\n")
	fmt.Fprintf(&summary, "Matrix check coverage: %.1f%% (%d entries: %d automated, %d partial, %d manual, %d todo)\n\n",
		pct, mtotal, mcounts["automated"], mcounts["partial"], mcounts["manual"], mcounts["todo"])
	for _, a := range asserts {
		checks = append(checks, checkJSON{a.name, a.ok, a.detail})
		status := "PASS"
		if !a.ok {
			status = "FAIL"
		}
		fmt.Fprintf(&summary, "%s %s (%s)\n", status, a.name, a.detail)
	}
	report["checks"] = checks
	summary.WriteString("\nSnapshots:\n")
	for _, s := range g.snapshots {
		fmt.Fprintf(&summary, "- %s dim=%d pos=%.1f,%.1f,%.1f chunks=%d blocks=%d entities=%d render=%dms files=%v\n",
			s.Label, s.Dimension, s.PlayerPos[0], s.PlayerPos[1], s.PlayerPos[2],
			s.Chunks, s.Blocks, s.Entities, s.RenderMs, s.Files)
	}
	if raw, err := json.MarshalIndent(report, "", "  "); err == nil {
		_ = os.WriteFile(filepath.Join(g.outDir, "report.json"), raw, 0o644)
	}
	_ = os.WriteFile(filepath.Join(g.outDir, "summary.txt"), []byte(summary.String()), 0o644)
	_ = os.WriteFile(filepath.Join(g.outDir, "MATRIX.md"), []byte(gfxMatrixMarkdown()), 0o644)
	fmt.Println("GFX report:", filepath.Join(g.outDir, "summary.txt"))
}
