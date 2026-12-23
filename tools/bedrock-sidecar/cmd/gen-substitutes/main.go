// Command gen-substitutes diffs the real Bedrock (new version) block
// registry against the real velors (old version) registry table and
// writes the multi-version substitute table:
//
//	substitutes/blocks-<new>-to-<old>.tsv
//	substitutes/biomes-<new>-to-<old>.tsv
//
// Nothing is invented. Every row is derived from the two registries
// by one of these rules, recorded in the row's provenance column:
//
//	exact            same state hash exists on the other side
//	                 (implicit: no row is written, identity applies)
//	same-name        block name exists on both sides but this state
//	                 does not; target is the other side's state of
//	                 the same block with the most matching property
//	                 values (ties: default state, then lowest hash)
//	family-suffix    new block name ends in "_<old block name>"; the
//	                 longest such old name is the target block, then
//	                 same-name state matching within it
//	family-prefix    new block name starts with "<old block name>_";
//	                 longest such old name wins, same state matching
//	family-strip     removing one leading material/age token
//	                 (waxed, exposed, weathered, oxidized, pale, ...)
//	                 or a trailing form token yields an old block name
//	placeholder      no mechanical rule matched; target is
//	                 minecraft:stone (downgrade only) so an old
//	                 client gets a solid, known block instead of a
//	                 protocol error. Every placeholder row is listed
//	                 on stderr and in the file header for manual
//	                 curation. The generator exits non-zero when
//	                 placeholder rows exist unless -allow-placeholder
//	                 is passed, so a new Bedrock bump cannot silently
//	                 ship uncovered blocks.
//
// The reverse direction (old -> new, for blocks an old client places
// or sends) is generated in the same file with direction=upgrade.
// Upgrade has no placeholder rule: an old block with no mechanical
// counterpart in the new registry gets NO row, and the Rust loader
// fails closed (error) on it instead of guessing.
//
// Table format (TSV, '#' header lines carry metadata):
//
//	direction  from_hash  from_name  from_state  to_hash  to_name
//	to_state  provenance
//
// from_state/to_state are canonical "key=value;key=value" (sorted,
// byte props as true/false), empty for a stateless block. Only
// non-identity rows are written. The header records both registry
// fingerprints (FNV-1a over the sorted state hashes) so the loader
// can refuse a table built for different registries.
package main

import (
	"flag"
	"fmt"
	"hash/fnv"
	"os"
	"path/filepath"
	"sort"
	"strings"

	"velors/bedrock-sidecar/internal/bedrockreg"
	"velors/bedrock-sidecar/internal/velorsreg"
)

// state is the common form both registries are diffed in.
type state struct {
	name  string
	props []velorsreg.Prop // sorted by key
	hash  int32
}

func (s state) canonical() string {
	parts := make([]string, len(s.props))
	for i, p := range s.props {
		parts[i] = p.Key + "=" + p.Value()
	}
	return strings.Join(parts, ";")
}

type registry struct {
	version  string
	byName   map[string][]state
	defaults map[string]state
	byHash   map[int32]state
	states   int
	names    int
}

func fingerprint(byHash map[int32]state) string {
	hashes := make([]int32, 0, len(byHash))
	for h := range byHash {
		hashes = append(hashes, h)
	}
	sort.Slice(hashes, func(i, j int) bool { return hashes[i] < hashes[j] })
	h := fnv.New64a()
	var b [4]byte
	for _, v := range hashes {
		b[0] = byte(v)
		b[1] = byte(v >> 8)
		b[2] = byte(v >> 16)
		b[3] = byte(v >> 24)
		_, _ = h.Write(b[:])
	}
	return fmt.Sprintf("%016x", h.Sum64())
}

func bedrockRegistry(hr *bedrockreg.Registry) *registry {
	r := &registry{
		version:  bedrockreg.GameVersion,
		byName:   map[string][]state{},
		defaults: map[string]state{},
		byHash:   map[int32]state{},
	}
	for i := 0; i < hr.Blocks.Len(); i++ {
		st, _ := hr.Blocks.State(uint32(i))
		var props []velorsreg.Prop
		for k, v := range st.Props {
			switch v := v.(type) {
			case uint8:
				props = append(props, velorsreg.Prop{Key: k, Tag: 1, Byte: v})
			case int32:
				props = append(props, velorsreg.Prop{Key: k, Tag: 3, Int: v})
			case string:
				props = append(props, velorsreg.Prop{Key: k, Tag: 8, Str: v})
			default:
				fmt.Fprintf(os.Stderr, "gen-substitutes: unexpected prop type %T for %s.%s\n", v, st.Name, k)
				os.Exit(1)
			}
		}
		sort.Slice(props, func(a, b int) bool { return props[a].Key < props[b].Key })
		s := state{name: st.Name, props: props, hash: hr.Hash[i]}
		// Cross-check: our hash implementation must agree with Bedrock.
		if got := velorsreg.BlockHash(s.name, s.props); got != s.hash {
			fmt.Fprintf(os.Stderr, "gen-substitutes: hash mismatch for %s %s: bedrock %d, ours %d\n",
				s.name, s.canonical(), s.hash, got)
			os.Exit(1)
		}
		r.byName[s.name] = append(r.byName[s.name], s)
		r.byHash[s.hash] = s
		r.states++
	}
	for name, dh := range hr.DefaultHash {
		r.defaults[name] = r.byHash[dh]
	}
	r.names = len(r.byName)
	return r
}

func velorsRegistry(vr *velorsreg.Registry) *registry {
	r := &registry{
		version:  velorsreg.GameVersion,
		byName:   map[string][]state{},
		defaults: map[string]state{},
		byHash:   map[int32]state{},
	}
	for _, name := range vr.Order {
		blk := vr.Blocks[name]
		for _, st := range blk.States {
			s := state{name: st.Name, props: st.Props, hash: st.Hash}
			r.byName[name] = append(r.byName[name], s)
			if _, dup := r.byHash[s.hash]; !dup {
				r.byHash[s.hash] = s
			}
			r.states++
		}
		d := blk.Default()
		r.defaults[name] = state{name: d.Name, props: d.Props, hash: d.Hash}
	}
	r.names = len(r.byName)
	return r
}

// propEquivalent reports whether two differently-named props carry
// the same value across versions (renamed/retyped state keys).
// Direction tables are velors' own conventions (src/registry.rs
// direction_of / face_of): direction 0=south,1=west,2=north,3=east;
// facing_direction 0=down,1=up,2=north,3=south,4=west,5=east.
func propEquivalent(a, b velorsreg.Prop) bool {
	if a == b {
		return true
	}
	// Normalize so a is the string-typed side when one side is.
	if a.Tag != 8 && b.Tag == 8 {
		a, b = b, a
	}
	if a.Tag == 8 && b.Tag == 3 {
		switch {
		case a.Key == "minecraft:cardinal_direction" && b.Key == "direction":
			return map[string]int32{"south": 0, "west": 1, "north": 2, "east": 3}[a.Str] == b.Int &&
				(a.Str == "south" || a.Str == "west" || a.Str == "north" || a.Str == "east")
		case (a.Key == "minecraft:facing_direction" || a.Key == "minecraft:block_face") &&
			b.Key == "facing_direction":
			v, ok := map[string]int32{
				"down": 0, "up": 1, "north": 2, "south": 3, "west": 4, "east": 5,
			}[a.Str]
			return ok && v == b.Int
		}
	}
	if a.Tag == 8 && b.Tag == 1 {
		switch {
		case a.Key == "minecraft:vertical_half" && b.Key == "upside_down_bit":
			return (a.Str == "top") == (b.Byte != 0) &&
				(a.Str == "top" || a.Str == "bottom")
		case a.Key == "creaking_heart_state" && b.Key == "active":
			return (a.Str == "awake") == (b.Byte != 0)
		}
	}
	return false
}

// bestState picks the state of targetName in dst whose property values
// match src most (exact key matches plus propEquivalent renames).
// Ties break to the default state, then to the lowest hash: fully
// deterministic.
func bestState(src state, dst *registry, targetName string) state {
	candidates := dst.byName[targetName]
	best := candidates[0]
	bestScore := -1
	for _, c := range candidates {
		score := 0
		for _, p := range c.props {
			for _, sp := range src.props {
				if propEquivalent(sp, p) {
					score++
					break
				}
			}
		}
		better := score > bestScore
		if score == bestScore {
			cDef := c.hash == dst.defaults[targetName].hash
			bDef := best.hash == dst.defaults[targetName].hash
			better = (cDef && !bDef) || (cDef == bDef && c.hash < best.hash)
		}
		if better {
			best, bestScore = c, score
		}
	}
	return best
}

// stripTokens are leading material/age adjectives and trailing form
// nouns removed by the family-strip rule. A strip only counts when
// the remainder is a real block name on the other side.
var stripLead = []string{
	"waxed", "exposed", "weathered", "oxidized", "pale", "resin",
	"sulfur", "cinnabar", "copper", "dried", "chiseled", "cut",
	"polished", "smooth", "mossy", "cracked", "infested", "dead",
	"white", "orange", "magenta", "light_blue", "yellow", "lime",
	"pink", "gray", "light_gray", "cyan", "purple", "blue", "brown",
	"green", "red", "black",
}
var stripTrail = []string{
	"slab", "stairs", "wall", "fence", "fence_gate", "door",
	"trapdoor", "button", "pressure_plate", "sign", "hanging_sign",
	"bricks", "brick", "tiles", "tile", "block", "lamp", "lantern",
	"chest", "shelf", "grate", "bulb", "bars", "chain", "rod",
}

// familyTarget finds a mechanical counterpart block name for a name
// that does not exist in dst. Returns "" when no rule matches.
func familyTarget(name string, dst *registry) (string, string) {
	short := strings.TrimPrefix(name, "minecraft:")
	// Longest old name that is a suffix/prefix at a '_' boundary.
	bestSuffix, bestPrefix := "", ""
	for dstName := range dst.byName {
		d := strings.TrimPrefix(dstName, "minecraft:")
		if len(d) >= len(short) {
			continue
		}
		if strings.HasSuffix(short, "_"+d) && len(d) > len(bestSuffix) {
			bestSuffix = d
		}
		if strings.HasPrefix(short, d+"_") && len(d) > len(bestPrefix) {
			bestPrefix = d
		}
	}
	// Suffix (form noun) beats prefix (material): copper_chest is a
	// chest, not copper. Require the suffix to be at least 4 chars
	// so "_ice"/"_log" style accidents stay rare and reviewable.
	if len(bestSuffix) >= 4 {
		return "minecraft:" + bestSuffix, "family-suffix"
	}
	if len(bestPrefix) >= 4 {
		return "minecraft:" + bestPrefix, "family-prefix"
	}
	for _, tok := range stripLead {
		if rest, ok := strings.CutPrefix(short, tok+"_"); ok {
			if _, exists := dst.byName["minecraft:"+rest]; exists {
				return "minecraft:" + rest, "family-strip"
			}
		}
	}
	for _, tok := range stripTrail {
		if rest, ok := strings.CutSuffix(short, "_"+tok); ok {
			if _, exists := dst.byName["minecraft:"+rest]; exists {
				return "minecraft:" + rest, "family-strip"
			}
		}
	}
	if bestSuffix != "" {
		return "minecraft:" + bestSuffix, "family-suffix"
	}
	if bestPrefix != "" {
		return "minecraft:" + bestPrefix, "family-prefix"
	}
	return "", ""
}

// curatedDowngrade / curatedUpgrade are explicit, reviewable
// name->name decisions for blocks no mechanical rule covers (new
// wood/stone families, renamed blocks). Provenance "curated".
// Targets are validated against the destination registry at
// generation time; a typo fails the generator, never ships.
var curatedDowngrade = map[string]string{
	// Shelves (new form) -> same wood's slab.
	"minecraft:acacia_shelf":   "minecraft:acacia_slab",
	"minecraft:birch_shelf":    "minecraft:birch_slab",
	"minecraft:cherry_shelf":   "minecraft:cherry_slab",
	"minecraft:crimson_shelf":  "minecraft:crimson_slab",
	"minecraft:dark_oak_shelf": "minecraft:dark_oak_slab",
	"minecraft:jungle_shelf":   "minecraft:jungle_slab",
	"minecraft:mangrove_shelf": "minecraft:mangrove_slab",
	"minecraft:oak_shelf":      "minecraft:oak_slab",
	"minecraft:pale_oak_shelf": "minecraft:pale_oak_slab",
	"minecraft:poplar_shelf":   "minecraft:pale_oak_slab",
	"minecraft:spruce_shelf":   "minecraft:spruce_slab",
	"minecraft:warped_shelf":   "minecraft:warped_slab",
	// Poplar (new wood) -> oak equivalents.
	"minecraft:poplar_button":         "minecraft:pale_oak_button",
	"minecraft:poplar_door":           "minecraft:pale_oak_door",
	"minecraft:poplar_double_slab":    "minecraft:pale_oak_double_slab",
	"minecraft:poplar_fence":          "minecraft:pale_oak_fence",
	"minecraft:poplar_hanging_sign":   "minecraft:pale_oak_hanging_sign",
	"minecraft:poplar_log":            "minecraft:pale_oak_log",
	"minecraft:poplar_planks":         "minecraft:pale_oak_planks",
	"minecraft:poplar_pressure_plate": "minecraft:pale_oak_pressure_plate",
	"minecraft:poplar_sapling":        "minecraft:pale_oak_sapling",
	"minecraft:poplar_slab":           "minecraft:pale_oak_slab",
	"minecraft:poplar_stairs":         "minecraft:pale_oak_stairs",
	"minecraft:poplar_wood":           "minecraft:pale_oak_wood",
	"minecraft:stripped_poplar_log":   "minecraft:stripped_pale_oak_log",
	"minecraft:stripped_poplar_wood":  "minecraft:stripped_pale_oak_wood",
	"minecraft:orange_poplar_leaves":  "minecraft:acacia_leaves",
	"minecraft:red_poplar_leaves":     "minecraft:mangrove_leaves",
	"minecraft:yellow_poplar_leaves":  "minecraft:azalea_leaves",
	// Sulfur / cinnabar / soulshale (new stone families).
	"minecraft:sulfur":                        "minecraft:yellow_terracotta",
	"minecraft:polished_sulfur":               "minecraft:yellow_terracotta",
	"minecraft:potent_sulfur":                 "minecraft:magma",
	"minecraft:sulfur_spike":                  "minecraft:pointed_dripstone",
	"minecraft:sulfur_bricks":                 "minecraft:end_bricks",
	"minecraft:sulfur_slab":                   "minecraft:end_stone_brick_slab",
	"minecraft:sulfur_double_slab":            "minecraft:end_stone_brick_double_slab",
	"minecraft:sulfur_stairs":                 "minecraft:sandstone_stairs",
	"minecraft:sulfur_wall":                   "minecraft:end_stone_brick_wall",
	"minecraft:polished_sulfur_slab":          "minecraft:end_stone_brick_slab",
	"minecraft:polished_sulfur_double_slab":   "minecraft:end_stone_brick_double_slab",
	"minecraft:polished_sulfur_stairs":        "minecraft:sandstone_stairs",
	"minecraft:polished_sulfur_wall":          "minecraft:end_stone_brick_wall",
	"minecraft:chiseled_sulfur":               "minecraft:chiseled_stone_bricks",
	"minecraft:cinnabar":                      "minecraft:red_terracotta",
	"minecraft:polished_cinnabar":             "minecraft:red_terracotta",
	"minecraft:cinnabar_bricks":               "minecraft:brick_block",
	"minecraft:cinnabar_slab":                 "minecraft:brick_slab",
	"minecraft:cinnabar_double_slab":          "minecraft:brick_double_slab",
	"minecraft:cinnabar_stairs":               "minecraft:brick_stairs",
	"minecraft:cinnabar_wall":                 "minecraft:brick_wall",
	"minecraft:polished_cinnabar_slab":        "minecraft:brick_slab",
	"minecraft:polished_cinnabar_double_slab": "minecraft:brick_double_slab",
	"minecraft:polished_cinnabar_stairs":      "minecraft:brick_stairs",
	"minecraft:polished_cinnabar_wall":        "minecraft:brick_wall",
	"minecraft:chiseled_cinnabar":             "minecraft:chiseled_stone_bricks",
	"minecraft:chiseled_soulshale":            "minecraft:chiseled_stone_bricks",
	// Polished calcite forms -> diorite forms (calcite forms are new too).
	"minecraft:polished_calcite_bricks":      "minecraft:stone_bricks",
	"minecraft:polished_calcite_slab":        "minecraft:diorite_slab",
	"minecraft:polished_calcite_double_slab": "minecraft:diorite_double_slab",
	"minecraft:polished_calcite_stairs":      "minecraft:diorite_stairs",
	"minecraft:polished_calcite_wall":        "minecraft:diorite_wall",
	// Singles.
	"minecraft:bush":                "minecraft:azalea",
	"minecraft:firefly_bush":        "minecraft:flowering_azalea",
	"minecraft:red_shrub":           "minecraft:azalea",
	"minecraft:copper_bars":         "minecraft:iron_bars",
	"minecraft:copper_golem_statue": "minecraft:copper_block",
	"minecraft:dried_ghast":         "minecraft:light_gray_concrete",
	"minecraft:icicle":              "minecraft:pointed_dripstone",
	"minecraft:leaf_litter":         "minecraft:brown_carpet",
	"minecraft:shelf_mushroom":      "minecraft:brown_mushroom",
	"minecraft:short_dry_grass":     "minecraft:short_grass",
	"minecraft:tall_dry_grass":      "minecraft:tall_grass",
	"minecraft:wildflowers":         "minecraft:pink_petals",
	// Shape+colour preserving forms (stairs->stairs, slab->slab).
	// Concrete/wool colour picks follow GeyserMC WildernessBoundConverter
	// (MIT, attribution in NOTICE.md); brown uses mangrove because
	// Geyser's cinnabar target does not exist in 1.21.50.
	"minecraft:white_concrete_stairs": "minecraft:smooth_quartz_stairs",
	"minecraft:white_concrete_slab": "minecraft:smooth_quartz_slab",
	"minecraft:white_concrete_double_slab": "minecraft:smooth_quartz_double_slab",
	"minecraft:orange_concrete_stairs": "minecraft:red_sandstone_stairs",
	"minecraft:orange_concrete_slab": "minecraft:red_sandstone_slab",
	"minecraft:orange_concrete_double_slab": "minecraft:red_sandstone_double_slab",
	"minecraft:magenta_concrete_stairs": "minecraft:polished_granite_stairs",
	"minecraft:magenta_concrete_slab": "minecraft:polished_granite_slab",
	"minecraft:magenta_concrete_double_slab": "minecraft:polished_granite_double_slab",
	"minecraft:light_blue_concrete_stairs": "minecraft:prismarine_bricks_stairs",
	"minecraft:light_blue_concrete_slab": "minecraft:prismarine_brick_slab",
	"minecraft:light_blue_concrete_double_slab": "minecraft:prismarine_brick_double_slab",
	"minecraft:yellow_concrete_stairs": "minecraft:bamboo_stairs",
	"minecraft:yellow_concrete_slab": "minecraft:bamboo_slab",
	"minecraft:yellow_concrete_double_slab": "minecraft:bamboo_double_slab",
	"minecraft:lime_concrete_stairs": "minecraft:prismarine_bricks_stairs",
	"minecraft:lime_concrete_slab": "minecraft:prismarine_brick_slab",
	"minecraft:lime_concrete_double_slab": "minecraft:prismarine_brick_double_slab",
	"minecraft:pink_concrete_stairs": "minecraft:granite_stairs",
	"minecraft:pink_concrete_slab": "minecraft:granite_slab",
	"minecraft:pink_concrete_double_slab": "minecraft:granite_double_slab",
	"minecraft:gray_concrete_stairs": "minecraft:andesite_stairs",
	"minecraft:gray_concrete_slab": "minecraft:andesite_slab",
	"minecraft:gray_concrete_double_slab": "minecraft:andesite_double_slab",
	"minecraft:light_gray_concrete_stairs": "minecraft:polished_andesite_stairs",
	"minecraft:light_gray_concrete_slab": "minecraft:polished_andesite_slab",
	"minecraft:light_gray_concrete_double_slab": "minecraft:polished_andesite_double_slab",
	"minecraft:cyan_concrete_stairs": "minecraft:warped_stairs",
	"minecraft:cyan_concrete_slab": "minecraft:warped_slab",
	"minecraft:cyan_concrete_double_slab": "minecraft:warped_double_slab",
	"minecraft:purple_concrete_stairs": "minecraft:purpur_stairs",
	"minecraft:purple_concrete_slab": "minecraft:purpur_slab",
	"minecraft:purple_concrete_double_slab": "minecraft:purpur_double_slab",
	"minecraft:blue_concrete_stairs": "minecraft:prismarine_stairs",
	"minecraft:blue_concrete_slab": "minecraft:prismarine_slab",
	"minecraft:blue_concrete_double_slab": "minecraft:prismarine_double_slab",
	"minecraft:brown_concrete_stairs": "minecraft:mangrove_stairs",
	"minecraft:brown_concrete_slab": "minecraft:mangrove_slab",
	"minecraft:brown_concrete_double_slab": "minecraft:mangrove_double_slab",
	"minecraft:green_concrete_stairs": "minecraft:dark_prismarine_stairs",
	"minecraft:green_concrete_slab": "minecraft:dark_prismarine_slab",
	"minecraft:green_concrete_double_slab": "minecraft:dark_prismarine_double_slab",
	"minecraft:red_concrete_stairs": "minecraft:crimson_stairs",
	"minecraft:red_concrete_slab": "minecraft:crimson_slab",
	"minecraft:red_concrete_double_slab": "minecraft:crimson_double_slab",
	"minecraft:black_concrete_stairs": "minecraft:blackstone_stairs",
	"minecraft:black_concrete_slab": "minecraft:blackstone_slab",
	"minecraft:black_concrete_double_slab": "minecraft:blackstone_double_slab",
	"minecraft:white_wool_stairs": "minecraft:smooth_quartz_stairs",
	"minecraft:white_wool_slab": "minecraft:smooth_quartz_slab",
	"minecraft:white_wool_double_slab": "minecraft:smooth_quartz_double_slab",
	"minecraft:orange_wool_stairs": "minecraft:red_sandstone_stairs",
	"minecraft:orange_wool_slab": "minecraft:red_sandstone_slab",
	"minecraft:orange_wool_double_slab": "minecraft:red_sandstone_double_slab",
	"minecraft:magenta_wool_stairs": "minecraft:polished_granite_stairs",
	"minecraft:magenta_wool_slab": "minecraft:polished_granite_slab",
	"minecraft:magenta_wool_double_slab": "minecraft:polished_granite_double_slab",
	"minecraft:light_blue_wool_stairs": "minecraft:prismarine_bricks_stairs",
	"minecraft:light_blue_wool_slab": "minecraft:prismarine_brick_slab",
	"minecraft:light_blue_wool_double_slab": "minecraft:prismarine_brick_double_slab",
	"minecraft:yellow_wool_stairs": "minecraft:bamboo_stairs",
	"minecraft:yellow_wool_slab": "minecraft:bamboo_slab",
	"minecraft:yellow_wool_double_slab": "minecraft:bamboo_double_slab",
	"minecraft:lime_wool_stairs": "minecraft:prismarine_bricks_stairs",
	"minecraft:lime_wool_slab": "minecraft:prismarine_brick_slab",
	"minecraft:lime_wool_double_slab": "minecraft:prismarine_brick_double_slab",
	"minecraft:pink_wool_stairs": "minecraft:granite_stairs",
	"minecraft:pink_wool_slab": "minecraft:granite_slab",
	"minecraft:pink_wool_double_slab": "minecraft:granite_double_slab",
	"minecraft:gray_wool_stairs": "minecraft:andesite_stairs",
	"minecraft:gray_wool_slab": "minecraft:andesite_slab",
	"minecraft:gray_wool_double_slab": "minecraft:andesite_double_slab",
	"minecraft:light_gray_wool_stairs": "minecraft:polished_andesite_stairs",
	"minecraft:light_gray_wool_slab": "minecraft:polished_andesite_slab",
	"minecraft:light_gray_wool_double_slab": "minecraft:polished_andesite_double_slab",
	"minecraft:cyan_wool_stairs": "minecraft:warped_stairs",
	"minecraft:cyan_wool_slab": "minecraft:warped_slab",
	"minecraft:cyan_wool_double_slab": "minecraft:warped_double_slab",
	"minecraft:purple_wool_stairs": "minecraft:purpur_stairs",
	"minecraft:purple_wool_slab": "minecraft:purpur_slab",
	"minecraft:purple_wool_double_slab": "minecraft:purpur_double_slab",
	"minecraft:blue_wool_stairs": "minecraft:prismarine_stairs",
	"minecraft:blue_wool_slab": "minecraft:prismarine_slab",
	"minecraft:blue_wool_double_slab": "minecraft:prismarine_double_slab",
	"minecraft:brown_wool_stairs": "minecraft:mangrove_stairs",
	"minecraft:brown_wool_slab": "minecraft:mangrove_slab",
	"minecraft:brown_wool_double_slab": "minecraft:mangrove_double_slab",
	"minecraft:green_wool_stairs": "minecraft:dark_prismarine_stairs",
	"minecraft:green_wool_slab": "minecraft:dark_prismarine_slab",
	"minecraft:green_wool_double_slab": "minecraft:dark_prismarine_double_slab",
	"minecraft:red_wool_stairs": "minecraft:crimson_stairs",
	"minecraft:red_wool_slab": "minecraft:crimson_slab",
	"minecraft:red_wool_double_slab": "minecraft:crimson_double_slab",
	"minecraft:black_wool_stairs": "minecraft:blackstone_stairs",
	"minecraft:black_wool_slab": "minecraft:blackstone_slab",
	"minecraft:black_wool_double_slab": "minecraft:blackstone_double_slab",
	"minecraft:bamboo_shelf": "minecraft:bamboo_slab",
	"minecraft:cactus_flower": "minecraft:pink_petals",
	"minecraft:calcite_double_slab": "minecraft:diorite_double_slab",
	"minecraft:calcite_pillar": "minecraft:quartz_pillar",
	"minecraft:calcite_slab": "minecraft:diorite_slab",
	"minecraft:calcite_stairs": "minecraft:diorite_stairs",
	"minecraft:calcite_wall": "minecraft:diorite_wall",
	"minecraft:cinnabar_brick_double_slab": "minecraft:brick_double_slab",
	"minecraft:cinnabar_brick_slab": "minecraft:brick_slab",
	"minecraft:cinnabar_brick_stairs": "minecraft:brick_stairs",
	"minecraft:cinnabar_brick_wall": "minecraft:brick_wall",
	"minecraft:exposed_copper_bars": "minecraft:iron_bars",
	"minecraft:oxidized_copper_bars": "minecraft:iron_bars",
	"minecraft:packed_ice_brick_double_slab": "minecraft:prismarine_brick_double_slab",
	"minecraft:packed_ice_brick_slab": "minecraft:prismarine_brick_slab",
	"minecraft:packed_ice_brick_stairs": "minecraft:prismarine_bricks_stairs",
	"minecraft:packed_ice_brick_wall": "minecraft:prismarine_wall",
	"minecraft:polished_calcite_brick_double_slab": "minecraft:stone_brick_double_slab",
	"minecraft:polished_calcite_brick_slab": "minecraft:stone_brick_slab",
	"minecraft:polished_calcite_brick_stairs": "minecraft:stone_brick_stairs",
	"minecraft:polished_calcite_brick_wall": "minecraft:stone_brick_wall",
	"minecraft:poplar_fence_gate": "minecraft:pale_oak_fence_gate",
	"minecraft:poplar_standing_sign": "minecraft:pale_oak_standing_sign",
	"minecraft:poplar_trapdoor": "minecraft:pale_oak_trapdoor",
	"minecraft:poplar_wall_sign": "minecraft:pale_oak_wall_sign",
	"minecraft:snow_brick_double_slab": "minecraft:quartz_double_slab",
	"minecraft:snow_brick_slab": "minecraft:quartz_slab",
	"minecraft:snow_brick_stairs": "minecraft:quartz_stairs",
	"minecraft:snow_brick_wall": "minecraft:diorite_wall",
	"minecraft:sulfur_brick_double_slab": "minecraft:end_stone_brick_double_slab",
	"minecraft:sulfur_brick_slab": "minecraft:end_stone_brick_slab",
	"minecraft:sulfur_brick_stairs": "minecraft:sandstone_stairs",
	"minecraft:sulfur_brick_wall": "minecraft:end_stone_brick_wall",
	"minecraft:waxed_copper_bars": "minecraft:iron_bars",
	"minecraft:waxed_exposed_copper_bars": "minecraft:iron_bars",
	"minecraft:waxed_oxidized_copper_bars": "minecraft:iron_bars",
	"minecraft:waxed_weathered_copper_bars": "minecraft:iron_bars",
	"minecraft:weathered_copper_bars": "minecraft:iron_bars",
}

var curatedUpgrade = map[string]string{
	// Renamed in the new registry.
	"minecraft:chain": "minecraft:iron_chain",
}

type row struct {
	direction  string
	from, to   state
	provenance string
}

type stats struct {
	exact, sameName, family, curated, placeholder, uncovered int
	newNames, removedNames                                   []string
	placeholderNames                                         []string
}

// diff generates rows mapping every src state into dst. direction is
// "downgrade" (new->old, placeholder allowed) or "upgrade"
// (old->new, fail-closed: uncovered states get no row).
func diff(src, dst *registry, direction string) ([]row, stats) {
	var rows []row
	var st stats
	familyCache := map[string][2]string{}
	placeholderSeen := map[string]bool{}
	for name := range src.byName {
		if _, ok := dst.byName[name]; !ok {
			if direction == "downgrade" {
				st.newNames = append(st.newNames, name)
			} else {
				st.removedNames = append(st.removedNames, name)
			}
		}
	}
	sort.Strings(st.newNames)
	sort.Strings(st.removedNames)

	// Deterministic order: by name, then hash.
	names := make([]string, 0, len(src.byName))
	for n := range src.byName {
		names = append(names, n)
	}
	sort.Strings(names)
	for _, name := range names {
		states := append([]state(nil), src.byName[name]...)
		sort.Slice(states, func(i, j int) bool { return states[i].hash < states[j].hash })
		_, nameInDst := dst.byName[name]
		for _, s := range states {
			if _, ok := dst.byHash[s.hash]; ok {
				st.exact++
				continue
			}
			if nameInDst {
				rows = append(rows, row{direction, s, bestState(s, dst, name), "same-name"})
				st.sameName++
				continue
			}
			ft, cached := familyCache[name]
			if !cached {
				// Curated (reviewed, shape/colour-preserving) wins
				// over the mechanical family rule: family-prefix
				// turned stairs/slabs into full blocks and brick
				// forms of ice/snow/calcite into red brick.
				curated := curatedDowngrade
				if direction == "upgrade" {
					curated = curatedUpgrade
				}
				target, prov := "", ""
				if ct, ok := curated[name]; ok {
					if _, exists := dst.byName[ct]; !exists {
						fmt.Fprintf(os.Stderr, "gen-substitutes: curated target %s for %s not in destination registry\n", ct, name)
						os.Exit(1)
					}
					target, prov = ct, "curated"
				}
				if target == "" {
					target, prov = familyTarget(name, dst)
				}
				ft = [2]string{target, prov}
				familyCache[name] = ft
			}
			if ft[0] != "" {
				rows = append(rows, row{direction, s, bestState(s, dst, ft[0]), ft[1]})
				if ft[1] == "curated" {
					st.curated++
				} else {
					st.family++
				}
				continue
			}
			if direction == "downgrade" {
				rows = append(rows, row{direction, s, dst.defaults["minecraft:stone"], "placeholder"})
				st.placeholder++
				if !placeholderSeen[name] {
					placeholderSeen[name] = true
					st.placeholderNames = append(st.placeholderNames, name)
				}
			} else {
				st.uncovered++
			}
		}
	}
	sort.Strings(st.placeholderNames)
	return rows, st
}

func main() {
	dataDir := flag.String("data-dir", "", "Bedrock registry data dir (see bedrock-sidecar)")
	velorsPath := flag.String("velors-registry", "../../data/block_registry.txt",
		"velors block_registry.txt (old-version registry)")
	outDir := flag.String("out", "substitutes", "output directory")
	allowPlaceholder := flag.Bool("allow-placeholder", false,
		"exit 0 even when placeholder rows were needed (they are still listed)")
	flag.Parse()

	hr, dir, err := bedrockreg.Load(*dataDir)
	if err != nil {
		fatal(err)
	}
	vr, err := velorsreg.Load(*velorsPath)
	if err != nil {
		fatal(err)
	}
	newReg := bedrockRegistry(hr)
	oldReg := velorsRegistry(vr)
	fmt.Fprintf(os.Stderr, "new (Bedrock %s @ %s, data %s): %d states, %d names\n",
		newReg.version, bedrockreg.PinnedCommit[:12], dir, newReg.states, newReg.names)
	fmt.Fprintf(os.Stderr, "old (velors %s, %s): %d states, %d names\n",
		oldReg.version, *velorsPath, oldReg.states, oldReg.names)

	downRows, down := diff(newReg, oldReg, "downgrade")
	upRows, up := diff(oldReg, newReg, "upgrade")
	fmt.Fprintf(os.Stderr, "downgrade %s->%s: exact=%d same-name=%d family=%d curated=%d placeholder=%d (new names=%d)\n",
		newReg.version, oldReg.version, down.exact, down.sameName, down.family, down.curated, down.placeholder, len(down.newNames))
	fmt.Fprintf(os.Stderr, "upgrade %s->%s: exact=%d same-name=%d family=%d curated=%d uncovered=%d (removed names=%d)\n",
		oldReg.version, newReg.version, up.exact, up.sameName, up.family, up.curated, up.uncovered, len(up.removedNames))
	if len(down.placeholderNames) > 0 {
		fmt.Fprintf(os.Stderr, "placeholder names (need manual curation): %s\n",
			strings.Join(down.placeholderNames, ", "))
	}
	if len(up.removedNames) > 0 {
		fmt.Fprintf(os.Stderr, "old names absent in new registry: %s\n",
			strings.Join(up.removedNames, ", "))
	}

	if err := os.MkdirAll(*outDir, 0o755); err != nil {
		fatal(err)
	}
	blocksPath := filepath.Join(*outDir,
		fmt.Sprintf("blocks-%s-to-%s.tsv", newReg.version, oldReg.version))
	var b strings.Builder
	fmt.Fprintf(&b, "# velors multi-version block substitute table\n")
	fmt.Fprintf(&b, "# schema=1\n")
	fmt.Fprintf(&b, "# new_version=%s\n", newReg.version)
	fmt.Fprintf(&b, "# old_version=%s\n", oldReg.version)
	fmt.Fprintf(&b, "# bedrock_commit=%s\n", bedrockreg.PinnedCommit)
	fmt.Fprintf(&b, "# new_states=%d new_names=%d new_fingerprint=%s\n",
		newReg.states, newReg.names, fingerprint(newReg.byHash))
	fmt.Fprintf(&b, "# old_states=%d old_names=%d old_fingerprint=%s\n",
		oldReg.states, oldReg.names, fingerprint(oldReg.byHash))
	fmt.Fprintf(&b, "# downgrade_exact=%d downgrade_same_name=%d downgrade_family=%d downgrade_curated=%d downgrade_placeholder=%d\n",
		down.exact, down.sameName, down.family, down.curated, down.placeholder)
	fmt.Fprintf(&b, "# upgrade_exact=%d upgrade_same_name=%d upgrade_family=%d upgrade_curated=%d upgrade_uncovered=%d\n",
		up.exact, up.sameName, up.family, up.curated, up.uncovered)
	fmt.Fprintf(&b, "# placeholder_names=%s\n", strings.Join(down.placeholderNames, ","))
	fmt.Fprintf(&b, "# identity rows are implicit: a hash with no row maps to itself\n")
	fmt.Fprintf(&b, "# direction\tfrom_hash\tfrom_name\tfrom_state\tto_hash\tto_name\tto_state\tprovenance\n")
	for _, r := range append(downRows, upRows...) {
		fmt.Fprintf(&b, "%s\t%d\t%s\t%s\t%d\t%s\t%s\t%s\n",
			r.direction, r.from.hash, r.from.name, r.from.canonical(),
			r.to.hash, r.to.name, r.to.canonical(), r.provenance)
	}
	if err := os.WriteFile(blocksPath, []byte(b.String()), 0o644); err != nil {
		fatal(err)
	}
	fmt.Fprintf(os.Stderr, "wrote %s (%d rows)\n", blocksPath, len(downRows)+len(upRows))

	writeBiomes(*outDir, hr)

	if down.placeholder > 0 && !*allowPlaceholder {
		fmt.Fprintf(os.Stderr, "gen-substitutes: %d placeholder rows need manual curation; "+
			"re-run with -allow-placeholder to accept them explicitly\n", down.placeholder)
		os.Exit(2)
	}
}

// writeBiomes diffs Bedrock biome ids against the velors biome table
// compiled into src/biome_params.rs. That table is Rust source, so
// the old side is read from a small checked-in snapshot the caller
// regenerates; to keep this tool honest it only writes the Bedrock
// side plus ids velors is known to share when -velors-biomes is
// given. Without it, it writes the Bedrock biome list alone and says
// so in the header.
var velorsBiomesPath = flag.String("velors-biomes", "",
	"optional TSV of velors biome id<TAB>name rows (from biome_params.rs)")

func writeBiomes(outDir string, hr *bedrockreg.Registry) {
	type brow struct {
		id   uint32
		name string
	}
	rows := make([]brow, 0, len(hr.BiomeIDs))
	for name, id := range hr.BiomeIDs {
		rows = append(rows, brow{id, "minecraft:" + name})
	}
	sort.Slice(rows, func(i, j int) bool { return rows[i].id < rows[j].id })

	oldByName := map[string]int{}
	oldByID := map[int]string{}
	if *velorsBiomesPath != "" {
		raw, err := os.ReadFile(*velorsBiomesPath)
		if err != nil {
			fatal(err)
		}
		for _, line := range strings.Split(string(raw), "\n") {
			if line == "" || strings.HasPrefix(line, "#") {
				continue
			}
			f := strings.Split(line, "\t")
			if len(f) != 2 {
				fatal(fmt.Errorf("bad velors biome row %q", line))
			}
			var id int
			if _, err := fmt.Sscanf(f[0], "%d", &id); err != nil {
				fatal(err)
			}
			oldByName[f[1]] = id
			oldByID[id] = f[1]
		}
	}

	var b strings.Builder
	fmt.Fprintf(&b, "# velors multi-version biome substitute table\n")
	fmt.Fprintf(&b, "# schema=1\n")
	fmt.Fprintf(&b, "# new_version=%s\n", bedrockreg.GameVersion)
	fmt.Fprintf(&b, "# old_version=%s\n", velorsreg.GameVersion)
	fmt.Fprintf(&b, "# bedrock_commit=%s\n", bedrockreg.PinnedCommit)
	if *velorsBiomesPath == "" {
		fmt.Fprintf(&b, "# WARNING: generated without -velors-biomes; old side unknown, no downgrade rows\n")
	}
	fmt.Fprintf(&b, "# direction\tfrom_id\tfrom_name\tto_id\tto_name\tprovenance\n")
	down, exact := 0, 0
	for _, r := range rows {
		if oldID, ok := oldByName[r.name]; ok && oldID == int(r.id) {
			exact++
			continue
		}
		if oldID, ok := oldByName[r.name]; ok {
			fmt.Fprintf(&b, "downgrade\t%d\t%s\t%d\t%s\tsame-name\n", r.id, r.name, oldID, r.name)
			down++
			continue
		}
		if *velorsBiomesPath != "" {
			// New biome with no old counterpart: curated nearest
			// old biome, else plains placeholder.
			curated := map[string]struct {
				id   int
				name string
			}{
				"minecraft:sulfur_caves":   {188, "minecraft:dripstone_caves"},
				"minecraft:ice_caves":      {188, "minecraft:dripstone_caves"},
				"minecraft:dappled_forest": {4, "minecraft:forest"},
			}
			if ct, ok := curated[r.name]; ok {
				if oldByName[ct.name] != ct.id {
					fatal(fmt.Errorf("curated biome target %s id %d not in velors biome table", ct.name, ct.id))
				}
				fmt.Fprintf(&b, "downgrade\t%d\t%s\t%d\t%s\tcurated\n", r.id, r.name, ct.id, ct.name)
			} else {
				fmt.Fprintf(&b, "downgrade\t%d\t%s\t1\tminecraft:plains\tplaceholder\n", r.id, r.name)
				fmt.Fprintf(os.Stderr, "biome placeholder: %s (id %d) -> plains\n", r.name, r.id)
			}
			down++
		}
	}
	// Upgrade: old biomes absent from the new registry.
	newByName := map[string]uint32{}
	for _, r := range rows {
		newByName[r.name] = r.id
	}
	up := 0
	for name, id := range oldByName {
		if _, ok := newByName[name]; !ok {
			fmt.Fprintf(os.Stderr, "biome upgrade uncovered (fail-closed, no row): %s (old id %d)\n", name, id)
			up++
		}
	}
	fmt.Fprintf(os.Stderr, "biomes: new=%d exact=%d downgrade_rows=%d upgrade_uncovered=%d\n",
		len(rows), exact, down, up)
	path := filepath.Join(outDir,
		fmt.Sprintf("biomes-%s-to-%s.tsv", bedrockreg.GameVersion, velorsreg.GameVersion))
	if err := os.WriteFile(path, []byte(b.String()), 0o644); err != nil {
		fatal(err)
	}
	fmt.Fprintf(os.Stderr, "wrote %s\n", path)
}

func fatal(err error) {
	fmt.Fprintln(os.Stderr, "gen-substitutes:", err)
	os.Exit(1)
}
