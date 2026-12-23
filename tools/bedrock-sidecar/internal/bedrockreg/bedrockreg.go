// Package bedrockreg loads the Bedrock block registry and biome IDs from a
// Bedrock worldgen checkout (overworld/testdata: the BDS-exported palette
// the Bedrock test suite itself uses). The data files stay in the Bedrock
// checkout; nothing of Bedrock is copied into velors.
package bedrockreg

import (
	"fmt"
	"os"
	"path/filepath"
	"sort"

	"github.com/bedrock-bedrock/worldgen/biome"
	"github.com/bedrock-bedrock/worldgen/blocks"
)

// PinnedCommit is the Bedrock worldgen commit this sidecar is built and
// tested against. install.sh clones exactly this commit.
const PinnedCommit = "995e1f2cec685921d338e57bfd71684ae37ca4b1"

// GameVersion is the Bedrock version the pinned Bedrock registry targets
// (worldgen README badge at the pinned commit).
const GameVersion = "1.26.70"

// Registry bundles the loaded Bedrock registry with derived indexes.
type Registry struct {
	Blocks   *blocks.Registry
	BiomeIDs map[string]uint32 // bare name (no "minecraft:") -> id
	// Hash[i] is the Bedrock FNV-1a runtime hash of state i, the same
	// hash velors codec::block_hash computes.
	Hash []int32
	// Names is the sorted set of block names ("minecraft:...").
	Names []string
	// DefaultHash maps block name -> hash of its default state.
	DefaultHash map[string]int32
}

// DataDirCandidates returns the directories searched for the Bedrock
// registry data files, in order. explicit (flag/env) wins when set.
func DataDirCandidates(explicit string) []string {
	if explicit != "" {
		return []string{explicit}
	}
	var out []string
	if v := os.Getenv("BEDROCK_DATA_DIR"); v != "" {
		out = append(out, v)
	}
	if v := os.Getenv("BEDROCK_WORLDGEN_DIR"); v != "" {
		out = append(out, filepath.Join(v, "overworld", "testdata"))
	}
	out = append(out, filepath.Join(".bedrock", "worldgen", "overworld", "testdata"))
	if exe, err := os.Executable(); err == nil {
		dir := filepath.Dir(exe)
		out = append(out,
			filepath.Join(dir, ".bedrock", "worldgen", "overworld", "testdata"),
			filepath.Join(dir, "..", ".bedrock", "worldgen", "overworld", "testdata"),
		)
	}
	return out
}

// Load finds the data directory and loads the registry. It fails
// closed: any missing file is an error naming every path tried.
func Load(explicit string) (*Registry, string, error) {
	candidates := DataDirCandidates(explicit)
	var tried []string
	for _, dir := range candidates {
		palette := filepath.Join(dir, "block_palette.nbt")
		if _, err := os.Stat(palette); err != nil {
			tried = append(tried, palette)
			continue
		}
		reg, err := loadFrom(dir)
		if err != nil {
			return nil, dir, err
		}
		return reg, dir, nil
	}
	return nil, "", fmt.Errorf("bedrockreg: block_palette.nbt not found; tried %v (run install.sh or set BEDROCK_WORLDGEN_DIR)", tried)
}

func loadFrom(dir string) (*Registry, error) {
	open := func(name string) (*os.File, error) {
		f, err := os.Open(filepath.Join(dir, name))
		if err != nil {
			return nil, fmt.Errorf("bedrockreg: %w", err)
		}
		return f, nil
	}
	palette, err := open("block_palette.nbt")
	if err != nil {
		return nil, err
	}
	defer palette.Close()
	types, err := open("block_types.json")
	if err != nil {
		return nil, err
	}
	defer types.Close()
	reg, err := blocks.Load(palette, types)
	if err != nil {
		return nil, fmt.Errorf("bedrockreg: load blocks: %w", err)
	}
	// Light/translucency sharpen generation (canopy shading etc.);
	// the Bedrock tests load them too. Missing files are an error, not
	// a silent quality downgrade.
	light, err := open("block_light.json")
	if err != nil {
		return nil, err
	}
	defer light.Close()
	if err := reg.LoadLight(light); err != nil {
		return nil, fmt.Errorf("bedrockreg: load light: %w", err)
	}
	trans, err := open("block_translucency.json")
	if err != nil {
		return nil, err
	}
	defer trans.Close()
	if err := reg.LoadTranslucency(trans); err != nil {
		return nil, fmt.Errorf("bedrockreg: load translucency: %w", err)
	}
	biomesFile, err := open("biomes.json")
	if err != nil {
		return nil, err
	}
	defer biomesFile.Close()
	ids, err := biome.LoadIDs(biomesFile)
	if err != nil {
		return nil, fmt.Errorf("bedrockreg: load biomes: %w", err)
	}

	out := &Registry{
		Blocks:      reg,
		BiomeIDs:    ids,
		Hash:        make([]int32, reg.Len()),
		DefaultHash: map[string]int32{},
	}
	nameSet := map[string]bool{}
	for i := 0; i < reg.Len(); i++ {
		st, ok := reg.State(uint32(i))
		if !ok {
			return nil, fmt.Errorf("bedrockreg: state %d out of range", i)
		}
		out.Hash[i] = int32(blocks.Hash(st))
		nameSet[st.Name] = true
	}
	for name := range nameSet {
		out.Names = append(out.Names, name)
		if idx, ok := reg.Default(name); ok {
			out.DefaultHash[name] = out.Hash[idx]
		}
	}
	sort.Strings(out.Names)
	return out, nil
}
