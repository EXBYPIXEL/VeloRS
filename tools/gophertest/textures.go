package main

// Optional vanilla texture support (072-graphical-client).
//
// Textures come from Mojang's official bedrock-samples resource
// pack, downloaded LOCALLY by the developer (see
// tools/graphical-client/README.md). License: (c) Mojang AB, all
// rights reserved, Minecraft EULA — the samples exist for add-on
// development/QA reference. They are never committed to this repo,
// never bundled in the APK/server, and renders using them are QA
// screenshots only. Without a local pack the client falls back to
// the hand colour palette in render.go.
//
// Mapping: block name -> resource_pack/blocks.json textures
// (up/down/side) -> textures/terrain_texture.json texture_data ->
// PNG file. Legacy blocks.json keys (grass, planks, log, ...) are
// aliased from modern registry names. Grey biome-tinted textures
// (grass top, leaves, water) get a fixed plains tint — real biome
// tinting is a stated limit.

import (
	"encoding/json"
	"fmt"
	"image"
	"image/color"
	_ "image/png"
	"os"
	"path/filepath"
	"regexp"
	"strings"
)

type gfxTextures struct {
	dir       string // resource_pack dir
	blocks    map[string]any
	terrain   map[string]any
	items     map[string]any
	cache     map[string]*image.RGBA // texture key -> 16x16 (top frame)
	missing   map[string]bool
	usedKeys  map[string]bool
	tintedAvg map[string]color.RGBA
	blockTex  map[string]*image.RGBA // block|face -> texture
}

func stripJSONComments(raw []byte) []byte {
	// bedrock-samples JSON carries // comments. Only strip whole
	// comment tails outside strings is overkill here: no string
	// value in these files contains "//".
	re := regexp.MustCompile(`(?m)//.*$`)
	return re.ReplaceAll(raw, nil)
}

func loadJSONFile(path string, v any) error {
	raw, err := os.ReadFile(path)
	if err != nil {
		return err
	}
	return json.Unmarshal(stripJSONComments(raw), v)
}

// findResourcePack auto-detects the local bedrock-samples pack.
func findResourcePack() string {
	cands := []string{
		filepath.Join("..", "graphical-client", "local", "bedrock-samples", "resource_pack"),
		filepath.Join("tools", "graphical-client", "local", "bedrock-samples", "resource_pack"),
	}
	if exe, err := os.Executable(); err == nil {
		dir := filepath.Dir(exe)
		cands = append(cands, filepath.Join(dir, "..", "graphical-client", "local", "bedrock-samples", "resource_pack"))
	}
	for _, c := range cands {
		if _, err := os.Stat(filepath.Join(c, "blocks.json")); err == nil {
			return c
		}
	}
	return ""
}

func loadTextures(dir string) (*gfxTextures, error) {
	t := &gfxTextures{
		dir: dir, cache: map[string]*image.RGBA{},
		missing: map[string]bool{}, usedKeys: map[string]bool{},
		tintedAvg: map[string]color.RGBA{},
		blockTex:  map[string]*image.RGBA{},
	}
	if err := loadJSONFile(filepath.Join(dir, "blocks.json"), &t.blocks); err != nil {
		return nil, err
	}
	var terrain struct {
		TextureData map[string]any `json:"texture_data"`
	}
	if err := loadJSONFile(filepath.Join(dir, "textures", "terrain_texture.json"), &terrain); err != nil {
		return nil, err
	}
	t.terrain = terrain.TextureData
	var items struct {
		TextureData map[string]any `json:"texture_data"`
	}
	if err := loadJSONFile(filepath.Join(dir, "textures", "item_texture.json"), &items); err == nil {
		t.items = items.TextureData
	}
	return t, nil
}

// blockKeyCandidates maps a modern registry name to legacy
// blocks.json keys, best first.
func blockKeyCandidates(name string) []string {
	n := strings.TrimPrefix(name, "minecraft:")
	aliases := map[string]string{
		"grass_block": "grass", "dirt_path": "grass_path",
		"oak_planks": "planks", "oak_log": "log", "oak_leaves": "leaves",
		"oak_door": "wooden_door", "oak_trapdoor": "trapdoor",
		"oak_fence": "fence", "oak_stairs": "oak_stairs",
		"oak_slab": "wooden_slab", "oak_sapling": "sapling",
		"stone_bricks": "stonebrick", "brick": "brick_block",
		"bricks": "brick_block", "nether_bricks": "nether_brick",
		"end_stone_bricks": "end_bricks", "snow_block": "snow",
		"snow": "snow_layer", "short_grass": "tallgrass",
		"fern": "tallgrass", "large_fern": "double_plant",
		"sunflower": "double_plant", "lilac": "double_plant",
		"rose_bush": "double_plant", "peony": "double_plant",
		"melon": "melon_block", "pumpkin": "pumpkin",
		"carved_pumpkin": "pumpkin", "jack_o_lantern": "lit_pumpkin",
		"glowstone": "glowstone", "magma_block": "magma",
		"nether_wart_block": "nether_wart_block",
		"red_nether_bricks": "red_nether_brick",
		"quartz_block":      "quartz_block", "smooth_quartz": "quartz_block",
		"prismarine": "prismarine", "sea_lantern": "sea_lantern",
		"sponge": "sponge", "wet_sponge": "sponge",
		"cobweb": "web", "dead_bush": "deadbush",
		"sugar_cane": "reeds", "cactus": "cactus",
		"brown_mushroom_block": "brown_mushroom_block",
		"red_mushroom_block":   "red_mushroom_block",
		"mushroom_stem":        "brown_mushroom_block",
		"tnt":                  "tnt", "bed": "bed", "white_bed": "bed",
		"white_wool": "wool", "wool": "wool",
		"glass_pane": "glass_pane", "iron_bars": "iron_bars",
		"ladder": "ladder", "rail": "rail", "vine": "vine",
		"lily_pad": "waterlily", "soul_sand": "soul_sand",
		"mycelium": "mycelium", "podzol": "podzol",
		"coarse_dirt": "coarse_dirt", "farmland": "farmland",
		"bookshelf": "bookshelf", "enchanting_table": "enchanting_table",
		"brewing_stand": "brewing_stand", "cauldron": "cauldron",
		"hopper": "hopper", "dropper": "dropper", "dispenser": "dispenser",
		"piston": "piston", "sticky_piston": "sticky_piston",
		"redstone_lamp": "redstone_lamp", "lit_redstone_lamp": "lit_redstone_lamp",
		"daylight_detector": "daylight_detector",
		"observer":          "observer", "target": "target",
		"beehive": "beehive", "bee_nest": "bee_nest",
		"campfire": "campfire", "soul_campfire": "soul_campfire",
		"respawn_anchor": "respawn_anchor", "lodestone": "lodestone",
		"sculk": "sculk", "sculk_sensor": "sculk_sensor",
		"mangrove_roots": "mangrove_roots", "mud": "mud",
		"packed_mud": "packed_mud", "mud_bricks": "mud_bricks",
		"cherry_log": "cherry_log", "pale_oak_log": "pale_oak_log",
	}
	var out []string
	if a, ok := aliases[n]; ok {
		out = append(out, a)
	}
	out = append(out, n)
	// Wood-variant fallback: spruce_planks -> planks, birch_log -> log...
	for _, suffix := range []string{"_planks", "_log", "_leaves", "_door", "_trapdoor",
		"_fence_gate", "_fence", "_stairs", "_slab", "_sapling", "_button",
		"_pressure_plate", "_sign", "_hanging_sign", "_wood"} {
		if strings.HasSuffix(n, suffix) {
			base := strings.TrimPrefix(suffix, "_")
			out = append(out, base)
			if suffix == "_door" {
				out = append(out, "wooden_door")
			}
			if suffix == "_slab" {
				out = append(out, "wooden_slab")
			}
		}
	}
	// Colour-variant fallback: red_wool -> wool, blue_bed -> bed...
	for _, suffix := range []string{"_wool", "_bed", "_carpet", "_stained_glass",
		"_stained_glass_pane", "_concrete", "_concrete_powder", "_terracotta",
		"_glazed_terracotta", "_candle", "_banner", "_shulker_box"} {
		if strings.HasSuffix(n, suffix) {
			out = append(out, strings.TrimPrefix(suffix, "_"))
		}
	}
	if strings.HasSuffix(n, "_stairs") {
		out = append(out, strings.TrimSuffix(n, "_stairs")+"_stairs")
	}
	return out
}

// textureKeyFor returns the terrain texture key for a block face:
// face 1 = up/top, -1 = down, 0 = side.
func (t *gfxTextures) textureKeyFor(blockName string, face int) string {
	for _, key := range blockKeyCandidates(blockName) {
		rawEntry, ok := t.blocks[key]
		if !ok {
			continue
		}
		entry, ok := rawEntry.(map[string]any)
		if !ok {
			continue
		}
		for _, field := range []string{"textures", "carried_textures"} {
			raw, ok := entry[field]
			if !ok {
				continue
			}
			switch v := raw.(type) {
			case string:
				return v
			case map[string]any:
				want := []string{"side", "up", "down", "north", "south", "east", "west"}
				if face == 1 {
					want = []string{"up", "side", "north"}
				} else if face == -1 {
					want = []string{"down", "side", "up"}
				}
				for _, w := range want {
					if s, ok := v[w].(string); ok {
						return s
					}
				}
			}
		}
	}
	return ""
}

func (t *gfxTextures) texturePath(key string) string {
	entry, ok := t.terrain[key]
	if !ok {
		// Some blocks.json values are already file-ish names.
		return filepath.Join(t.dir, "textures", "blocks", key+".png")
	}
	m, ok := entry.(map[string]any)
	if !ok {
		return ""
	}
	switch v := m["textures"].(type) {
	case string:
		return filepath.Join(t.dir, v+".png")
	case []any:
		for _, e := range v {
			switch e := e.(type) {
			case string:
				return filepath.Join(t.dir, e+".png")
			case map[string]any:
				if p, ok := e["path"].(string); ok {
					return filepath.Join(t.dir, p+".png")
				}
			}
		}
	}
	return ""
}

// texture returns a 16x16 RGBA (top frame of animated strips), or
// nil when unavailable (TGA-only, missing, ...).
func (t *gfxTextures) texture(key string) *image.RGBA {
	if key == "" {
		return nil
	}
	if img, ok := t.cache[key]; ok {
		return img
	}
	if t.missing[key] {
		return nil
	}
	path := t.texturePath(key)
	f, err := os.Open(path)
	if err != nil {
		// Carried/opaque variants often exist as PNG when the
		// base is TGA (grass_side, leaves).
		for _, alt := range []string{"_carried", "_opaque"} {
			if f2, err2 := os.Open(strings.TrimSuffix(path, ".png") + alt + ".png"); err2 == nil {
				f, err = f2, nil
				break
			}
		}
	}
	if err != nil {
		t.missing[key] = true
		return nil
	}
	defer f.Close()
	src, _, err := image.Decode(f)
	if err != nil {
		t.missing[key] = true
		return nil
	}
	b := src.Bounds()
	w, h := b.Dx(), b.Dy()
	if h > w {
		h = w // animated strip: first frame
	}
	out := image.NewRGBA(image.Rect(0, 0, 16, 16))
	for y := 0; y < 16; y++ {
		for x := 0; x < 16; x++ {
			sx := b.Min.X + x*w/16
			sy := b.Min.Y + y*h/16
			out.Set(x, y, src.At(sx, sy))
		}
	}
	t.cache[key] = out
	t.usedKeys[key] = true
	return out
}

func tintFor(blockName, key string) (color.RGBA, bool) {
	n := strings.TrimPrefix(blockName, "minecraft:")
	switch {
	case strings.Contains(n, "leaves"):
		return rgba(72, 181, 52), true
	case n == "grass_block" || n == "short_grass" || n == "tall_grass" ||
		n == "fern" || n == "large_fern" || n == "vine" || n == "lily_pad":
		return rgba(121, 192, 90), true
	case strings.Contains(n, "water"):
		return rgba(63, 118, 228), true
	}
	return color.RGBA{}, false
}

func applyTint(c color.RGBA, tint color.RGBA) color.RGBA {
	// Grey texture * tint / 255, preserving alpha.
	return color.RGBA{
		uint8(uint16(c.R) * uint16(tint.R) / 255),
		uint8(uint16(c.G) * uint16(tint.G) / 255),
		uint8(uint16(c.B) * uint16(tint.B) / 255),
		c.A,
	}
}

// blockTexture resolves+caches the texture image for a block face.
func (t *gfxTextures) blockTexture(blockName string, face int) *image.RGBA {
	ck := fmt.Sprintf("%s|%d", blockName, face)
	if img, ok := t.blockTex[ck]; ok {
		return img
	}
	img := t.texture(t.textureKeyFor(blockName, face))
	t.blockTex[ck] = img
	return img
}

// sample returns the texel at (u,v) in [0,1) for a block face.
func (t *gfxTextures) sample(blockName string, face int, u, v float64) (color.RGBA, bool) {
	key := ""
	img := t.blockTexture(blockName, face)
	if img == nil {
		return color.RGBA{}, false
	}
	x := int(u * 16)
	y := int(v * 16)
	if x < 0 {
		x = 0
	}
	if x > 15 {
		x = 15
	}
	if y < 0 {
		y = 0
	}
	if y > 15 {
		y = 15
	}
	c := img.RGBAAt(x, y)
	if tint, ok := tintFor(blockName, key); ok {
		c = applyTint(c, tint)
	}
	if c.A < 16 {
		return color.RGBA{}, false // transparent texel: caller falls back
	}
	c.A = 255
	return c, true
}

// average returns the mean texel colour (for small-scale views).
func (t *gfxTextures) average(blockName string, face int) (color.RGBA, bool) {
	key := ""
	cacheKey := fmt.Sprintf("%s|%d", blockName, face)
	if c, ok := t.tintedAvg[cacheKey]; ok {
		return c, true
	}
	img := t.blockTexture(blockName, face)
	if img == nil {
		return color.RGBA{}, false
	}
	var r, g, b, n int
	for y := 0; y < 16; y++ {
		for x := 0; x < 16; x++ {
			c := img.RGBAAt(x, y)
			if c.A < 16 {
				continue
			}
			r += int(c.R)
			g += int(c.G)
			b += int(c.B)
			n++
		}
	}
	if n == 0 {
		return color.RGBA{}, false
	}
	c := rgba(uint8(r/n), uint8(g/n), uint8(b/n))
	if tint, ok := tintFor(blockName, key); ok {
		c = applyTint(c, tint)
	}
	t.tintedAvg[cacheKey] = c
	return c, true
}

// itemIcon returns a 16x16 item texture, if mapped.
func (t *gfxTextures) itemIcon(itemName string) *image.RGBA {
	n := strings.TrimPrefix(itemName, "minecraft:")
	entry, ok := t.items[n]
	if !ok {
		return nil
	}
	m, ok := entry.(map[string]any)
	if !ok {
		return nil
	}
	var path string
	switch v := m["textures"].(type) {
	case string:
		path = filepath.Join(t.dir, v+".png")
	case []any:
		if len(v) > 0 {
			if s, ok := v[0].(string); ok {
				path = filepath.Join(t.dir, s+".png")
			}
		}
	}
	if path == "" {
		return nil
	}
	key := "item:" + n
	if img, ok := t.cache[key]; ok {
		return img
	}
	f, err := os.Open(path)
	if err != nil {
		return nil
	}
	defer f.Close()
	src, _, err := image.Decode(f)
	if err != nil {
		return nil
	}
	b := src.Bounds()
	out := image.NewRGBA(image.Rect(0, 0, 16, 16))
	for y := 0; y < 16; y++ {
		for x := 0; x < 16; x++ {
			out.Set(x, y, src.At(b.Min.X+x*b.Dx()/16, b.Min.Y+y*b.Dy()/16))
		}
	}
	t.cache[key] = out
	return out
}
