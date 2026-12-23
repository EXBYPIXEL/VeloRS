package main

import (
	"bytes"
	"image/png"
	"os"
	"path/filepath"
	"testing"

	"github.com/go-gl/mathgl/mgl32"
)

// Offline tests: no server needed. Registry hash must match the
// Rust codec known value (src/codec.rs known_hashes), chunk
// decoding must round-trip a synthetic LevelChunk payload built
// the way worldgen.rs builds it, and renders must produce PNGs.

func TestGfxBlockHashKnown(t *testing.T) {
	if got := gfxBlockHash("minecraft:stone", nil); got != -2144268767 {
		t.Fatalf("stone hash = %d, want -2144268767 (src/codec.rs)", got)
	}
}

func TestGfxRegistryLoad(t *testing.T) {
	path := findRegistry()
	if path == "" {
		t.Skip("block_registry.txt not found from test cwd")
	}
	g := newGfxState()
	if err := g.loadRegistry(path); err != nil {
		t.Fatal(err)
	}
	if len(g.registry) < 10000 {
		t.Fatalf("registry states = %d, want >10000", len(g.registry))
	}
	if name := g.blockName(-2144268767); name != "minecraft:stone" {
		t.Fatalf("hash -> %q, want minecraft:stone", name)
	}
	g.airHash = gfxBlockHash("minecraft:air", nil)
	if !g.isAir(g.airHash) {
		t.Fatal("air hash not recognised as air")
	}
}

// varint helpers mirroring the Bedrock wire form.
func putVaruint(b *bytes.Buffer, v uint64) {
	for {
		c := byte(v & 0x7F)
		v >>= 7
		if v != 0 {
			b.WriteByte(c | 0x80)
		} else {
			b.WriteByte(c)
			return
		}
	}
}
func putVarint(b *bytes.Buffer, v int64) {
	putVaruint(b, uint64((v<<1)^(v>>63)))
}

func TestGfxDecodeSyntheticChunkAndRender(t *testing.T) {
	g := newGfxState()
	g.enabled = true
	g.outDir = t.TempDir()
	if path := findRegistry(); path != "" {
		if err := g.loadRegistry(path); err != nil {
			t.Fatal(err)
		}
	}
	g.airHash = gfxBlockHash("minecraft:air", nil)
	stone := gfxBlockHash("minecraft:stone", nil)
	grass := gfxBlockHash("minecraft:grass_block", nil)

	// One subchunk (subY=4 => y 64..79) with stone at ly=0 and
	// grass at ly=1 in column (lx=1,lz=2), rest air; the other
	// 23 subchunks all-air; 24 uniform biome storages; border 0.
	var raw bytes.Buffer
	for sub := 0; sub < 24; sub++ {
		if sub != 8 { // minSubY -4, so subY=4 is index 8
			raw.Write([]byte{0x08, 0x00})
			continue
		}
		vals := make([]int32, 4096)
		for i := range vals {
			vals[i] = g.airHash
		}
		vals[(1<<8)|(2<<4)|0] = stone
		vals[(1<<8)|(2<<4)|1] = grass
		// Palette [air, stone, grass], bits=2.
		raw.Write([]byte{0x08, 0x01, (2 << 1) | 1})
		palIdx := map[int32]uint32{g.airHash: 0, stone: 1, grass: 2}
		for w := 0; w < 4096/16; w++ {
			var word uint32
			for j := 0; j < 16; j++ {
				word |= palIdx[vals[w*16+j]] << (j * 2)
			}
			raw.Write([]byte{byte(word), byte(word >> 8), byte(word >> 16), byte(word >> 24)})
		}
		putVarint(&raw, 3)
		putVarint(&raw, int64(g.airHash))
		putVarint(&raw, int64(stone))
		putVarint(&raw, int64(grass))
	}
	for i := 0; i < 24; i++ {
		raw.WriteByte(0x01) // uniform biome
		putVarint(&raw, 1)  // plains
	}
	raw.WriteByte(0x00) // border blocks

	var pkt bytes.Buffer
	putVarint(&pkt, 0)   // cx
	putVarint(&pkt, 0)   // cz
	putVarint(&pkt, 0)   // dimension
	putVaruint(&pkt, 24) // subchunk count
	pkt.WriteByte(0)     // cache disabled
	putVaruint(&pkt, uint64(raw.Len()))
	pkt.Write(raw.Bytes())

	g.mu.Lock()
	err := g.decodeLevelChunk(pkt.Bytes())
	g.mu.Unlock()
	if err != nil {
		t.Fatal(err)
	}
	if got := g.blocks[[4]int32{0, 1, 64, 2}]; got != stone {
		t.Fatalf("block (1,64,2) = %d want stone %d", got, stone)
	}
	if got := g.blocks[[4]int32{0, 1, 65, 2}]; got != grass {
		t.Fatalf("block (1,65,2) = %d want grass %d", got, grass)
	}
	if s := g.surface[[3]int32{0, 1, 2}]; s.y != 65 || s.hash != grass {
		t.Fatalf("surface = %+v want y=65 grass", s)
	}
	if g.biomes[[3]int32{0, 1, 2}] != 1 {
		t.Fatalf("biome = %d want 1", g.biomes[[3]int32{0, 1, 2}])
	}

	// Render smoke: all views encode as PNG.
	focus := mgl32.Vec3{1.5, 66, 2.5}
	g.playerPos = focus
	g.health = 20
	views := map[string]func() error{
		"top":     func() error { return png.Encode(&bytes.Buffer{}, g.renderTop(focus, "test")) },
		"section": func() error { return png.Encode(&bytes.Buffer{}, g.renderSection(focus, "test")) },
		"fpv":     func() error { return png.Encode(&bytes.Buffer{}, g.renderFPV(focus, "test", nil)) },
		"hud":     func() error { return png.Encode(&bytes.Buffer{}, g.renderHUD("test", nil, nil, 0, 0, 0)) },
	}
	for name, fn := range views {
		if err := fn(); err != nil {
			t.Fatalf("render %s: %v", name, err)
		}
	}
	if _, err := os.Stat(filepath.Join(g.outDir)); err != nil {
		t.Fatal(err)
	}
}

func TestGfxTexturesLocalPack(t *testing.T) {
	dir := findResourcePack()
	if dir == "" {
		t.Skip("no local bedrock-samples resource pack (optional, Mojang EULA local only)")
	}
	tex, err := loadTextures(dir)
	if err != nil {
		t.Fatal(err)
	}
	for _, block := range []string{"minecraft:grass_block", "minecraft:stone",
		"minecraft:tnt", "minecraft:oak_log", "minecraft:oak_leaves",
		"minecraft:netherrack", "minecraft:end_stone", "minecraft:chest"} {
		if _, ok := tex.average(block, 1); !ok {
			t.Errorf("no texture mapped for %s (key=%q)", block, tex.textureKeyFor(block, 1))
		}
		if _, ok := tex.sample(block, 0, 0.5, 0.5); !ok {
			t.Errorf("no side texture sample for %s", block)
		}
	}
	if tex.itemIcon("minecraft:diamond") == nil {
		t.Error("no diamond item icon")
	}
}

func TestGfxMatrixCoverage(t *testing.T) {
	pct, counts, total := gfxCoverage()
	if total < 50 || pct <= 0 || pct >= 100 {
		t.Fatalf("coverage pct=%.1f total=%d counts=%v", pct, total, counts)
	}
	ids := map[string]bool{}
	for _, e := range gfxMatrix {
		if ids[e.ID] {
			t.Fatalf("duplicate matrix id %s", e.ID)
		}
		ids[e.ID] = true
		switch e.Status {
		case "automated", "partial", "manual", "todo":
		default:
			t.Fatalf("bad status %q for %s", e.Status, e.ID)
		}
	}
}
