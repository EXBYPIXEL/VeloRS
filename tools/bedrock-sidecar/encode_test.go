package main

import (
	"bytes"
	"testing"

	"velors/bedrock-sidecar/internal/bedrockreg"
)

// Synthetic overworld-shaped chunk: layered terrain with a few
// hundred distinct states, per-block biomes, some water.
func syntheticChunk() (*server, *rawChunk) {
	const height = 384
	hash := make([]int32, 4096)
	for i := range hash {
		hash[i] = int32(i*2654435761) >> 8
	}
	s := &server{reg: &bedrockreg.Registry{Hash: hash}}
	blocks := make([]uint16, 256*height)
	biomes := make([]uint16, 256*height)
	water := make([]uint64, 256*height/64)
	for y := 0; y < height; y++ {
		for z := 0; z < 16; z++ {
			for x := 0; x < 16; x++ {
				i := y<<8 | z<<4 | x
				switch {
				case y < 60:
					blocks[i] = uint16(1 + (x*7+z*13+y)%300)
				case y < 64:
					blocks[i] = uint16(1 + (x+z)%5)
				case y == 64:
					blocks[i] = 2
					if x < 4 {
						water[i>>6] |= 1 << (i & 63)
					}
				default:
					blocks[i] = 0
				}
				biomes[i] = uint16((x/8 + z/8) % 4)
			}
		}
	}
	raw := &rawChunk{minY: -64, height: height, blocks: blocks,
		biomes: biomes, water: water}
	return s, raw
}

func TestEncodeChunkIntoDeterministicAndReused(t *testing.T) {
	s, raw := syntheticChunk()
	sc := encodePool.Get().(*encodeScratch)
	defer encodePool.Put(sc)
	var first []byte
	for i := 0; i < 3; i++ {
		w := &writer{buf: sc.buf[:0]}
		if err := s.encodeChunkInto(w, 7, dimOverworld, 3, -2, raw, sc); err != nil {
			t.Fatal(err)
		}
		sc.buf = w.buf
		if first == nil {
			first = append([]byte(nil), w.buf...)
		} else if !bytes.Equal(first, w.buf) {
			t.Fatalf("encode %d differs from first (scratch reuse leak)", i)
		}
	}
	if len(first) == 0 || first[0] != respChunk {
		t.Fatalf("bad payload head %v", first[:8])
	}
}

// Per-column biomes (nether/end) must encode exactly like the
// expanded per-block form.
func TestEncodeColumnBiomesMatchExpanded(t *testing.T) {
	s, raw := syntheticChunk()
	cols := make([]uint16, 256)
	for z := 0; z < 16; z++ {
		for x := 0; x < 16; x++ {
			cols[z<<4|x] = uint16((x + z*3) % 7)
		}
	}
	expanded := make([]uint16, 256*raw.height)
	for y := 0; y < raw.height; y++ {
		copy(expanded[y<<8:(y+1)<<8], cols)
	}
	encode := func(r *rawChunk) []byte {
		sc := encodePool.Get().(*encodeScratch)
		defer encodePool.Put(sc)
		w := &writer{buf: sc.buf[:0]}
		if err := s.encodeChunkInto(w, 1, dimNether, 0, 0, r, sc); err != nil {
			t.Fatal(err)
		}
		sc.buf = w.buf
		return append([]byte(nil), w.buf...)
	}
	rawCols := *raw
	rawCols.biomes, rawCols.biomeCols = nil, cols
	rawFull := *raw
	rawFull.biomes = expanded
	if a, b := encode(&rawCols), encode(&rawFull); !bytes.Equal(a, b) {
		t.Fatal("column-biome encode differs from expanded encode")
	}
}

func BenchmarkEncodeChunk(b *testing.B) {
	s, raw := syntheticChunk()
	sc := encodePool.Get().(*encodeScratch)
	defer encodePool.Put(sc)
	b.ReportAllocs()
	b.ResetTimer()
	for i := 0; i < b.N; i++ {
		w := &writer{buf: sc.buf[:0]}
		if err := s.encodeChunkInto(w, 7, dimOverworld, 3, -2, raw, sc); err != nil {
			b.Fatal(err)
		}
		sc.buf = w.buf
	}
}
