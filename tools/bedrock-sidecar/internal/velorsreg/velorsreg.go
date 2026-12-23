// Package velorsreg parses velors' own block registry table
// (data/block_registry.txt, the 1.21.50 registry src/registry.rs
// embeds) so the substitute-table generator diffs the two real
// registries. The parse mirrors Registry::load in src/registry.rs:
// K| state-key definitions, H| hardness table, then one row per block
// with state-key indices and ';'-separated state value tuples.
package velorsreg

import (
	"bufio"
	"fmt"
	"hash/fnv"
	"os"
	"sort"
	"strconv"
	"strings"
)

// GameVersion is the Bedrock version of the velors registry table.
const GameVersion = "1.21.50"

// Prop is one block-state property. Tag is the NBT tag velors hashes
// with: 1 = byte (bool keys), 3 = int, 8 = string.
type Prop struct {
	Key string
	Tag byte
	// Exactly one of these is meaningful, by Tag.
	Byte byte
	Int  int32
	Str  string
}

// Value renders the prop value canonically ("true"/"false" for byte
// props, decimal for int, raw for string) for table files.
func (p Prop) Value() string {
	switch p.Tag {
	case 1:
		if p.Byte != 0 {
			return "true"
		}
		return "false"
	case 3:
		return strconv.FormatInt(int64(p.Int), 10)
	default:
		return p.Str
	}
}

// State is one block state with its Bedrock runtime hash.
type State struct {
	Name  string // "minecraft:..."
	Props []Prop // sorted by key
	Hash  int32
}

// Block is one registry row: every state plus the default index.
type Block struct {
	Name         string
	States       []State
	DefaultIndex int
}

// Default returns the block's default state.
func (b *Block) Default() State { return b.States[b.DefaultIndex] }

// Registry is the parsed velors table.
type Registry struct {
	Blocks     map[string]*Block
	Order      []string // block names, file order
	StateCount int
	ByHash     map[int32]State
}

// BlockHash computes the Bedrock block-state runtime hash: FNV-1a
// 32-bit over little-endian NBT {name, states} with sorted keys. This
// is the same algorithm as velors codec::block_hash and Bedrock
// blocks.Hash; the generator cross-checks both sides agree on shared
// states.
func BlockHash(name string, props []Prop) int32 {
	sorted := make([]Prop, len(props))
	copy(sorted, props)
	sort.Slice(sorted, func(i, j int) bool { return sorted[i].Key < sorted[j].Key })
	var b []byte
	b = append(b, 0x0A, 0, 0)
	b = append(b, 0x08)
	b = appendNBTString(b, "name")
	b = appendNBTString(b, name)
	b = append(b, 0x0A)
	b = appendNBTString(b, "states")
	for _, p := range sorted {
		b = append(b, p.Tag)
		b = appendNBTString(b, p.Key)
		switch p.Tag {
		case 1:
			b = append(b, p.Byte)
		case 3:
			v := uint32(p.Int)
			b = append(b, byte(v), byte(v>>8), byte(v>>16), byte(v>>24))
		case 8:
			b = appendNBTString(b, p.Str)
		}
	}
	b = append(b, 0, 0)
	h := fnv.New32a()
	_, _ = h.Write(b)
	return int32(h.Sum32())
}

func appendNBTString(b []byte, s string) []byte {
	b = append(b, byte(len(s)), byte(len(s)>>8))
	return append(b, s...)
}

// Load parses the registry table at path. Malformed rows are errors:
// a silently skipped block would corrupt the substitute diff.
func Load(path string) (*Registry, error) {
	f, err := os.Open(path)
	if err != nil {
		return nil, fmt.Errorf("velorsreg: %w", err)
	}
	defer f.Close()

	type keyDef struct {
		name   string
		kind   byte // 'b', 'i', 's'
		values []string
	}
	var keys []keyDef
	reg := &Registry{Blocks: map[string]*Block{}, ByHash: map[int32]State{}}

	sc := bufio.NewScanner(f)
	sc.Buffer(make([]byte, 1<<20), 1<<24)
	lineNo := 0
	for sc.Scan() {
		lineNo++
		line := sc.Text()
		switch {
		case line == "":
			continue
		case strings.HasPrefix(line, "K|"):
			for _, entry := range strings.Split(line[2:], ";") {
				parts := strings.Split(entry, "~")
				if len(parts) < 2 {
					return nil, fmt.Errorf("velorsreg: %s:%d: bad key entry %q", path, lineNo, entry)
				}
				kd := keyDef{name: parts[0], kind: parts[1][0]}
				if len(parts) > 2 {
					kd.values = strings.Split(parts[2], ",")
				}
				keys = append(keys, kd)
			}
		case strings.HasPrefix(line, "H|"), strings.HasPrefix(line, "S|"):
			continue // hardness / stack sizes: not needed for the diff
		default:
			fields := strings.Split(line, "|")
			if len(fields) < 9 {
				return nil, fmt.Errorf("velorsreg: %s:%d: want >=9 fields, got %d", path, lineNo, len(fields))
			}
			name := "minecraft:" + fields[0]
			var keyIdx []int
			if fields[7] != "" {
				for _, s := range strings.Split(fields[7], ",") {
					i, err := strconv.Atoi(s)
					if err != nil || i < 0 || i >= len(keys) {
						return nil, fmt.Errorf("velorsreg: %s:%d: bad state-key index %q", path, lineNo, s)
					}
					keyIdx = append(keyIdx, i)
				}
			}
			blk := &Block{Name: name}
			for _, enc := range strings.Split(fields[8], ";") {
				var props []Prop
				if len(keyIdx) > 0 {
					vals := strings.Split(enc, ",")
					if len(vals) != len(keyIdx) {
						return nil, fmt.Errorf("velorsreg: %s:%d: state %q has %d values for %d keys", path, lineNo, enc, len(vals), len(keyIdx))
					}
					for j, v := range vals {
						kd := keys[keyIdx[j]]
						n, err := strconv.Atoi(v)
						if err != nil {
							return nil, fmt.Errorf("velorsreg: %s:%d: bad state value %q", path, lineNo, v)
						}
						switch kd.kind {
						case 'b':
							props = append(props, Prop{Key: kd.name, Tag: 1, Byte: byte(n)})
						case 's':
							if n < 0 || n >= len(kd.values) {
								return nil, fmt.Errorf("velorsreg: %s:%d: string value index %d out of range for %s", path, lineNo, n, kd.name)
							}
							props = append(props, Prop{Key: kd.name, Tag: 8, Str: kd.values[n]})
						default:
							props = append(props, Prop{Key: kd.name, Tag: 3, Int: int32(n)})
						}
					}
				}
				sort.Slice(props, func(i, j int) bool { return props[i].Key < props[j].Key })
				st := State{Name: name, Props: props, Hash: BlockHash(name, props)}
				blk.States = append(blk.States, st)
				if _, dup := reg.ByHash[st.Hash]; !dup {
					reg.ByHash[st.Hash] = st
				}
			}
			def, err := strconv.Atoi(fields[5])
			if err != nil || def < 0 || def >= len(blk.States) {
				return nil, fmt.Errorf("velorsreg: %s:%d: bad default index %q", path, lineNo, fields[5])
			}
			blk.DefaultIndex = def
			if _, dup := reg.Blocks[name]; dup {
				return nil, fmt.Errorf("velorsreg: %s:%d: duplicate block %s", path, lineNo, name)
			}
			reg.Blocks[name] = blk
			reg.Order = append(reg.Order, name)
			reg.StateCount += len(blk.States)
		}
	}
	if err := sc.Err(); err != nil {
		return nil, fmt.Errorf("velorsreg: %w", err)
	}
	if len(reg.Blocks) == 0 {
		return nil, fmt.Errorf("velorsreg: %s: no blocks parsed", path)
	}
	return reg, nil
}
