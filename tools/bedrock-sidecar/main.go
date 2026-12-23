// Command bedrock-sidecar is a separate process that imports the Bedrock
// worldgen library (github.com/bedrock-bedrock/worldgen, cloned at
// install time, never vendored into velors) and serves generated
// chunks to velors over stdin/stdout. Keeping Bedrock in its own
// process keeps its PolyForm Noncommercial terms on this binary only;
// velors itself stays LGPL and talks to it through the IPC protocol
// below. See README.md, LICENSE.bedrock, NOTICE.bedrock.md and
// ADDITIONAL-PERMISSIONS.bedrock.md.
//
// IPC protocol (all integers little-endian):
//
//	Frame: u32 payload_length, then payload. Payload[0] is the type.
//	Max frame payload: 64 MiB. Strings: u16 length + UTF-8 bytes,
//	except *_json fields: u32 length + UTF-8 bytes.
//
//	Requests:
//	  0x01 Hello:    req_id u32
//	  0x02 Generate: req_id u32, dimension u8 (0 overworld, 1 nether,
//	                 2 end), seed i64, chunk_x i32, chunk_z i32
//	  0x03 Registry: req_id u32
//	  0x04 Shutdown: req_id u32 (process exits 0 after flushing)
//
//	Responses:
//	  0x81 Hello: req_id u32, protocol u16, game_version str,
//	      bedrock_commit str, state_count u32, block_name_count u32,
//	      biome_count u32
//	  0x82 Chunk: req_id u32, dimension u8, chunk_x i32, chunk_z i32,
//	      min_y i16, subchunk_count u8,
//	      then per subchunk (bottom to top) the block layer:
//	        palette_len u16, palette block-state hashes i32[palette_len],
//	        bits_per_index u8 (0 = uniform, no index bytes follow),
//	        packed indices: 4096 entries, LSB-first bit packing,
//	        entry order lx<<8 | lz<<4 | ly (Bedrock subchunk order)
//	      then per subchunk the biome layer, same shape with u16
//	      biome-id palette entries,
//	      water_len u32 + water bitmap bytes (bit sub*4096+entry,
//	      LSB-first per byte; overworld only, empty otherwise),
//	      block_entity_count u32, then per block entity:
//	        x,y,z i32, loot_table str, has_loot_seed u8,
//	        loot_seed i64, data_json str32 (JSON object; may be "{}")
//	      entity_count u32, then per spawn record:
//	        x,y,z f64, yaw,pitch f32, identifier str, event str,
//	        persistent u8, source str, one_in i32, loot_table str,
//	        nbt_json str32 (empty when none)
//	      tick_count u32, then per pending tick:
//	        x,y,z i32, block_state_hash i32, delay i32
//	  0x83 Registry: req_id u32, state_count u32, then per state:
//	      hash i32, name str, is_default u8, prop_count u8, then per
//	      prop: key str, nbt_tag u8 (1 byte / 3 int / 8 string),
//	      value (u8 / i32 / str by tag).
//	      Then biome_count u32, per biome: id u32, name str
//	      ("minecraft:..." form).
//	  0xFF Error: req_id u32 (0 when unknown), message str32.
//
// Requests may be answered out of order; req_id correlates them.
// Diagnostics go to stderr only; stdout carries frames and nothing
// else.
package main

import (
	"bufio"
	"encoding/binary"
	"encoding/json"
	"flag"
	"fmt"
	"io"
	"math"
	"os"
	"sort"
	"sync"

	"github.com/bedrock-bedrock/worldgen/blocks"
	"github.com/bedrock-bedrock/worldgen/end"
	"github.com/bedrock-bedrock/worldgen/nether"
	"github.com/bedrock-bedrock/worldgen/overworld"
	"github.com/bedrock-bedrock/worldgen/structure"

	"velors/bedrock-sidecar/internal/bedrockreg"
)

const (
	protocolVersion = 1
	maxFrame        = 64 << 20

	reqHello    = 0x01
	reqGenerate = 0x02
	reqRegistry = 0x03
	reqShutdown = 0x04

	respHello    = 0x81
	respChunk    = 0x82
	respRegistry = 0x83
	respError    = 0xFF

	dimOverworld = 0
	dimNether    = 1
	dimEnd       = 2
)

func main() {
	dataDir := flag.String("data-dir", "", "Bedrock registry data dir (overworld/testdata in a worldgen checkout); default: BEDROCK_DATA_DIR / BEDROCK_WORLDGEN_DIR / ./.bedrock/worldgen")
	cacheSize := flag.Int("cache", 512, "per-generator chunk cache size")
	flag.Parse()

	reg, dir, err := bedrockreg.Load(*dataDir)
	if err != nil {
		fmt.Fprintln(os.Stderr, "bedrock-sidecar:", err)
		os.Exit(1)
	}
	fmt.Fprintf(os.Stderr, "bedrock-sidecar: registry %d states, %d names, %d biomes from %s (Bedrock %s @ %s)\n",
		reg.Blocks.Len(), len(reg.Names), len(reg.BiomeIDs), dir, bedrockreg.GameVersion, bedrockreg.PinnedCommit)

	s := &server{
		reg:       reg,
		cacheSize: *cacheSize,
		gens:      map[genKey]any{},
		out:       bufio.NewWriterSize(os.Stdout, 1<<16),
	}
	if err := s.serve(os.Stdin); err != nil {
		fmt.Fprintln(os.Stderr, "bedrock-sidecar:", err)
		os.Exit(1)
	}
}

type genKey struct {
	dim  byte
	seed int64
}

type server struct {
	reg       *bedrockreg.Registry
	cacheSize int

	mu   sync.Mutex // guards gens
	gens map[genKey]any

	wmu sync.Mutex // guards out
	out *bufio.Writer
	wg  sync.WaitGroup
}

func (s *server) serve(in io.Reader) error {
	r := bufio.NewReaderSize(in, 1<<16)
	var hdr [4]byte
	for {
		if _, err := io.ReadFull(r, hdr[:]); err != nil {
			if err == io.EOF {
				s.wg.Wait()
				return s.flush()
			}
			return fmt.Errorf("read frame header: %w", err)
		}
		n := binary.LittleEndian.Uint32(hdr[:])
		if n == 0 || n > maxFrame {
			return fmt.Errorf("bad frame length %d", n)
		}
		payload := make([]byte, n)
		if _, err := io.ReadFull(r, payload); err != nil {
			return fmt.Errorf("read frame: %w", err)
		}
		if payload[0] == reqShutdown {
			s.wg.Wait()
			return s.flush()
		}
		s.wg.Add(1)
		go func(p []byte) {
			defer s.wg.Done()
			s.handle(p)
		}(payload)
	}
}

func (s *server) flush() error {
	s.wmu.Lock()
	defer s.wmu.Unlock()
	return s.out.Flush()
}

func (s *server) writeFrame(payload []byte) {
	s.wmu.Lock()
	defer s.wmu.Unlock()
	var hdr [4]byte
	binary.LittleEndian.PutUint32(hdr[:], uint32(len(payload)))
	_, _ = s.out.Write(hdr[:])
	_, _ = s.out.Write(payload)
	_ = s.out.Flush()
}

func (s *server) writeError(reqID uint32, err error) {
	w := &writer{}
	w.u8(respError)
	w.u32(reqID)
	w.str32(err.Error())
	s.writeFrame(w.buf)
}

func (s *server) handle(p []byte) {
	reqID := uint32(0)
	defer func() {
		if r := recover(); r != nil {
			s.writeError(reqID, fmt.Errorf("panic: %v", r))
		}
	}()
	rd := &reader{buf: p}
	typ := rd.u8()
	reqID = rd.u32()
	if rd.err != nil {
		s.writeError(0, fmt.Errorf("short request: %w", rd.err))
		return
	}
	switch typ {
	case reqHello:
		w := &writer{}
		w.u8(respHello)
		w.u32(reqID)
		w.u16(protocolVersion)
		w.str(bedrockreg.GameVersion)
		w.str(bedrockreg.PinnedCommit)
		w.u32(uint32(s.reg.Blocks.Len()))
		w.u32(uint32(len(s.reg.Names)))
		w.u32(uint32(len(s.reg.BiomeIDs)))
		s.writeFrame(w.buf)
	case reqRegistry:
		s.writeFrame(s.registryPayload(reqID))
	case reqGenerate:
		dim := rd.u8()
		seed := rd.i64()
		cx := rd.i32()
		cz := rd.i32()
		if rd.err != nil {
			s.writeError(reqID, fmt.Errorf("short generate request: %w", rd.err))
			return
		}
		payload, err := s.generate(reqID, dim, seed, cx, cz)
		if err != nil {
			s.writeError(reqID, err)
			return
		}
		s.writeFrame(payload)
	default:
		s.writeError(reqID, fmt.Errorf("unknown request type 0x%02x", typ))
	}
}

func (s *server) registryPayload(reqID uint32) []byte {
	w := &writer{}
	w.u8(respRegistry)
	w.u32(reqID)
	w.u32(uint32(s.reg.Blocks.Len()))
	for i := 0; i < s.reg.Blocks.Len(); i++ {
		st, _ := s.reg.Blocks.State(uint32(i))
		w.i32(s.reg.Hash[i])
		w.str(st.Name)
		if dh, ok := s.reg.DefaultHash[st.Name]; ok && dh == s.reg.Hash[i] {
			w.u8(1)
		} else {
			w.u8(0)
		}
		keys := make([]string, 0, len(st.Props))
		for k := range st.Props {
			keys = append(keys, k)
		}
		sort.Strings(keys)
		w.u8(byte(len(keys)))
		for _, k := range keys {
			w.str(k)
			switch v := st.Props[k].(type) {
			case uint8:
				w.u8(1)
				w.u8(v)
			case int32:
				w.u8(3)
				w.i32(v)
			case string:
				w.u8(8)
				w.str(v)
			default:
				// Registry props are uint8/int32/string by
				// construction (blocks.State); anything else is a
				// Bedrock change this protocol must be revised for.
				w.u8(8)
				w.str(fmt.Sprintf("%v", v))
			}
		}
	}
	type biomeRow struct {
		id   uint32
		name string
	}
	rows := make([]biomeRow, 0, len(s.reg.BiomeIDs))
	for name, id := range s.reg.BiomeIDs {
		rows = append(rows, biomeRow{id, "minecraft:" + name})
	}
	sort.Slice(rows, func(i, j int) bool { return rows[i].id < rows[j].id })
	w.u32(uint32(len(rows)))
	for _, r := range rows {
		w.u32(r.id)
		w.str(r.name)
	}
	return w.buf
}

// generator returns (creating if needed) the cached generator for a
// dimension+seed. The cache is capped: past 12 generators it is
// cleared wholesale (world seeds do not change in practice).
func (s *server) generator(dim byte, seed int64) (any, error) {
	key := genKey{dim, seed}
	s.mu.Lock()
	defer s.mu.Unlock()
	if g, ok := s.gens[key]; ok {
		return g, nil
	}
	if len(s.gens) >= 12 {
		s.gens = map[genKey]any{}
	}
	var g any
	switch dim {
	case dimOverworld:
		ow, err := overworld.NewOverworld(seed, s.reg.Blocks, s.reg.BiomeIDs)
		if err != nil {
			return nil, fmt.Errorf("overworld generator: %w", err)
		}
		g = overworld.NewTerrainCache(ow, s.cacheSize)
	case dimNether:
		n, err := nether.New(seed, s.reg.Blocks, s.reg.BiomeIDs)
		if err != nil {
			return nil, fmt.Errorf("nether generator: %w", err)
		}
		g = nether.NewCache(n, s.cacheSize)
	case dimEnd:
		e, err := end.New(seed, s.reg.Blocks, s.reg.BiomeIDs)
		if err != nil {
			return nil, fmt.Errorf("end generator: %w", err)
		}
		g = end.NewCache(e, s.cacheSize)
	default:
		return nil, fmt.Errorf("unknown dimension %d", dim)
	}
	s.gens[key] = g
	return g, nil
}

// rawChunk is the dimension-neutral form the encoder consumes. Blocks
// and Biomes use Bedrock index order (y-minY)<<8 | z<<4 | x.
type rawChunk struct {
	minY   int
	height int
	blocks []uint16 // registry state indices
	biomes []uint16 // biome ids, per block
	water  []uint64 // bitmap over blocks index, may be nil
	bes    []structure.BlockEntity
	ents   []structure.EntitySpawn
	ticks  []overworld.Tick
}

func (s *server) generate(reqID uint32, dim byte, seed int64, cx, cz int32) ([]byte, error) {
	g, err := s.generator(dim, seed)
	if err != nil {
		return nil, err
	}
	var raw rawChunk
	switch dim {
	case dimOverworld:
		var c overworld.Chunk
		g.(*overworld.TerrainCache).Generate(cx, cz, &c)
		raw = rawChunk{
			minY: overworld.MinY, height: overworld.Height,
			blocks: c.Blocks[:], biomes: c.Biomes[:], water: c.Water[:],
			bes: c.BlockEntities, ents: c.Entities, ticks: c.Ticks,
		}
	case dimNether:
		var c nether.Chunk
		g.(*nether.Cache).Generate(cx, cz, &c)
		raw = rawChunk{
			minY: 0, height: nether.Height,
			blocks: c.Blocks[:], biomes: expandColumnBiomes(c.Biomes[:], nether.Height),
			bes: c.BlockEntities, ents: c.Entities,
		}
	case dimEnd:
		var c end.Chunk
		g.(*end.Cache).Generate(cx, cz, &c)
		raw = rawChunk{
			minY: 0, height: end.Height,
			blocks: c.Blocks[:], biomes: expandColumnBiomes(c.Biomes[:], end.Height),
			bes: c.BlockEntities, ents: c.Entities,
		}
	}
	return s.encodeChunk(reqID, dim, cx, cz, &raw)
}

func expandColumnBiomes(col []uint16, height int) []uint16 {
	out := make([]uint16, 256*height)
	for y := 0; y < height; y++ {
		copy(out[y<<8:(y+1)<<8], col)
	}
	return out
}

func (s *server) encodeChunk(reqID uint32, dim byte, cx, cz int32, raw *rawChunk) ([]byte, error) {
	subs := raw.height / 16
	w := &writer{}
	w.u8(respChunk)
	w.u32(reqID)
	w.u8(dim)
	w.i32(cx)
	w.i32(cz)
	w.i16(int16(raw.minY))
	w.u8(byte(subs))

	// Block layers: palette of runtime hashes.
	for sub := 0; sub < subs; sub++ {
		palette := []int32{}
		indexOf := map[uint16]uint16{}
		indices := make([]uint16, 4096)
		for lx := 0; lx < 16; lx++ {
			for lz := 0; lz < 16; lz++ {
				for ly := 0; ly < 16; ly++ {
					bedrockIdx := (sub*16+ly)<<8 | lz<<4 | lx
					state := raw.blocks[bedrockIdx]
					pi, ok := indexOf[state]
					if !ok {
						pi = uint16(len(palette))
						indexOf[state] = pi
						palette = append(palette, s.reg.Hash[state])
					}
					indices[lx<<8|lz<<4|ly] = pi
				}
			}
		}
		w.u16(uint16(len(palette)))
		for _, h := range palette {
			w.i32(h)
		}
		writeIndices(w, indices, len(palette))
	}
	// Biome layers: palette of biome ids.
	for sub := 0; sub < subs; sub++ {
		palette := []uint16{}
		indexOf := map[uint16]uint16{}
		indices := make([]uint16, 4096)
		for lx := 0; lx < 16; lx++ {
			for lz := 0; lz < 16; lz++ {
				for ly := 0; ly < 16; ly++ {
					bedrockIdx := (sub*16+ly)<<8 | lz<<4 | lx
					id := raw.biomes[bedrockIdx]
					pi, ok := indexOf[id]
					if !ok {
						pi = uint16(len(palette))
						indexOf[id] = pi
						palette = append(palette, id)
					}
					indices[lx<<8|lz<<4|ly] = pi
				}
			}
		}
		w.u16(uint16(len(palette)))
		for _, id := range palette {
			w.u16(id)
		}
		writeIndices(w, indices, len(palette))
	}
	// Water bitmap, reordered to sub*4096 + (lx<<8|lz<<4|ly).
	if raw.water == nil {
		w.u32(0)
	} else {
		bits := make([]byte, raw.height*256/8)
		for sub := 0; sub < subs; sub++ {
			for lx := 0; lx < 16; lx++ {
				for lz := 0; lz < 16; lz++ {
					for ly := 0; ly < 16; ly++ {
						bedrockIdx := (sub*16+ly)<<8 | lz<<4 | lx
						if raw.water[bedrockIdx>>6]&(1<<(bedrockIdx&63)) != 0 {
							out := sub*4096 | lx<<8 | lz<<4 | ly
							bits[out>>3] |= 1 << (out & 7)
						}
					}
				}
			}
		}
		w.u32(uint32(len(bits)))
		w.bytes(bits)
	}
	// Block entities.
	w.u32(uint32(len(raw.bes)))
	for _, be := range raw.bes {
		w.i32(be.X)
		w.i32(be.Y)
		w.i32(be.Z)
		w.str(be.LootTable)
		seed, hasSeed := lootSeed(be.Data)
		if hasSeed {
			w.u8(1)
		} else {
			w.u8(0)
		}
		w.i64(seed)
		data := be.Data
		if data == nil {
			data = map[string]any{}
		}
		js, err := json.Marshal(data)
		if err != nil {
			return nil, fmt.Errorf("block entity at %d,%d,%d: marshal data: %w", be.X, be.Y, be.Z, err)
		}
		w.str32(string(js))
	}
	// Entity spawn records.
	w.u32(uint32(len(raw.ents)))
	for _, e := range raw.ents {
		w.f64(e.X)
		w.f64(e.Y)
		w.f64(e.Z)
		w.f32(e.Yaw)
		w.f32(e.Pitch)
		w.str(e.Identifier)
		w.str(e.Event)
		if e.Persistent {
			w.u8(1)
		} else {
			w.u8(0)
		}
		w.str(e.Source)
		w.i32(e.OneIn)
		w.str(e.LootTable)
		if e.NBT == nil {
			w.str32("")
		} else {
			js, err := json.Marshal(e.NBT)
			if err != nil {
				return nil, fmt.Errorf("entity %s: marshal nbt: %w", e.Identifier, err)
			}
			w.str32(string(js))
		}
	}
	// Pending block ticks (overworld; empty elsewhere).
	w.u32(uint32(len(raw.ticks)))
	for _, t := range raw.ticks {
		w.i32(t.X)
		w.i32(t.Y)
		w.i32(t.Z)
		if int(t.Block) >= len(s.reg.Hash) {
			return nil, fmt.Errorf("tick at %d,%d,%d: block state %d out of registry range", t.X, t.Y, t.Z, t.Block)
		}
		w.i32(s.reg.Hash[t.Block])
		w.i32(t.Delay)
	}
	return w.buf, nil
}

func lootSeed(data map[string]any) (int64, bool) {
	if data == nil {
		return 0, false
	}
	v, ok := data["LootTableSeed"]
	if !ok {
		return 0, false
	}
	switch n := v.(type) {
	case int64:
		return n, true
	case int32:
		return int64(n), true
	case int:
		return int64(n), true
	case float64:
		return int64(n), true
	}
	return 0, false
}

// writeIndices writes bits_per_index + LSB-first packed indices.
// A single-entry palette is uniform: bits=0 and no index bytes.
func writeIndices(w *writer, indices []uint16, paletteLen int) {
	if paletteLen <= 1 {
		w.u8(0)
		return
	}
	bits := 0
	for (1 << bits) < paletteLen {
		bits++
	}
	w.u8(byte(bits))
	packed := make([]byte, (len(indices)*bits+7)/8)
	for i, v := range indices {
		bitPos := i * bits
		bytePos := bitPos >> 3
		shift := uint(bitPos & 7)
		packed[bytePos] |= byte(v << shift)
		if shift+uint(bits) > 8 {
			packed[bytePos+1] |= byte(v >> (8 - shift))
		}
		if shift+uint(bits) > 16 {
			packed[bytePos+2] |= byte(v >> (16 - shift))
		}
	}
	w.bytes(packed)
}

// --- little-endian writer/reader ---

type writer struct{ buf []byte }

func (w *writer) u8(v byte)    { w.buf = append(w.buf, v) }
func (w *writer) u16(v uint16) { w.buf = binary.LittleEndian.AppendUint16(w.buf, v) }
func (w *writer) i16(v int16)  { w.u16(uint16(v)) }
func (w *writer) u32(v uint32) { w.buf = binary.LittleEndian.AppendUint32(w.buf, v) }
func (w *writer) i32(v int32)  { w.u32(uint32(v)) }
func (w *writer) i64(v int64)  { w.buf = binary.LittleEndian.AppendUint64(w.buf, uint64(v)) }
func (w *writer) f32(v float32) {
	w.u32(math.Float32bits(v))
}
func (w *writer) f64(v float64) {
	w.buf = binary.LittleEndian.AppendUint64(w.buf, math.Float64bits(v))
}
func (w *writer) bytes(b []byte) { w.buf = append(w.buf, b...) }
func (w *writer) str(s string) {
	w.u16(uint16(len(s)))
	w.buf = append(w.buf, s...)
}
func (w *writer) str32(s string) {
	w.u32(uint32(len(s)))
	w.buf = append(w.buf, s...)
}

type reader struct {
	buf []byte
	pos int
	err error
}

func (r *reader) take(n int) []byte {
	if r.err != nil {
		return make([]byte, n)
	}
	if r.pos+n > len(r.buf) {
		r.err = io.ErrUnexpectedEOF
		return make([]byte, n)
	}
	b := r.buf[r.pos : r.pos+n]
	r.pos += n
	return b
}
func (r *reader) u8() byte    { return r.take(1)[0] }
func (r *reader) u32() uint32 { return binary.LittleEndian.Uint32(r.take(4)) }
func (r *reader) i32() int32  { return int32(r.u32()) }
func (r *reader) i64() int64  { return int64(binary.LittleEndian.Uint64(r.take(8))) }

// Compile-time check that the registry type stays the one blocks.Load
// returns; guards against silent API drift at the pinned commit.
var _ *blocks.Registry
