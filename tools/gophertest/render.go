package main

// Headless PNG rendering for the graphical client (worker S).
// Hand colour palette by block name + voxel raycast. This is a QA
// visualisation of decoded packets, NOT Bedrock rendering: no
// textures, models, lighting, fog, water transparency or entity
// animation. See graphical.go header.

import (
	"fmt"
	"image"
	"image/color"
	"image/png"
	"math"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"time"

	"github.com/go-gl/mathgl/mgl32"
	"golang.org/x/image/font"
	"golang.org/x/image/font/basicfont"
	"golang.org/x/image/math/fixed"
)

type gfxInvSlot struct {
	name  string
	count int
}

func rgba(r, g, b uint8) color.RGBA { return color.RGBA{r, g, b, 255} }

func shade(c color.RGBA, f float64) color.RGBA {
	clamp := func(v float64) uint8 {
		if v < 0 {
			return 0
		}
		if v > 255 {
			return 255
		}
		return uint8(v)
	}
	return color.RGBA{clamp(float64(c.R) * f), clamp(float64(c.G) * f), clamp(float64(c.B) * f), 255}
}

// blockColor: ordered keyword palette. Unknown blocks get a stable
// hash colour so they stand out instead of vanishing.
func blockColor(name string, hash int32) color.RGBA {
	n := strings.TrimPrefix(name, "minecraft:")
	switch {
	case strings.HasPrefix(n, "unknown#"):
		h := uint32(hash)
		return rgba(uint8(120+h%120), uint8(40+(h>>8)%80), uint8(160+(h>>16)%95))
	case n == "water" || n == "flowing_water" || strings.Contains(n, "bubble_column"):
		return rgba(52, 95, 218)
	case n == "lava" || n == "flowing_lava":
		return rgba(232, 96, 16)
	case n == "grass_block":
		return rgba(95, 159, 53)
	case n == "grass_path" || n == "dirt_path":
		return rgba(160, 135, 84)
	case strings.Contains(n, "leaves"):
		return rgba(58, 122, 40)
	case strings.HasSuffix(n, "_log") || strings.HasSuffix(n, "_wood") || strings.Contains(n, "stem"):
		return rgba(106, 84, 50)
	case strings.Contains(n, "planks"):
		return rgba(176, 144, 88)
	case strings.Contains(n, "door") || strings.Contains(n, "trapdoor") || strings.Contains(n, "fence") || strings.Contains(n, "sign"):
		return rgba(150, 116, 66)
	case n == "dirt" || n == "coarse_dirt" || n == "rooted_dirt" || n == "podzol" || n == "mycelium" || n == "mud":
		return rgba(134, 96, 67)
	case strings.Contains(n, "sand") && !strings.Contains(n, "sandstone"):
		return rgba(220, 207, 163)
	case strings.Contains(n, "sandstone"):
		return rgba(216, 203, 158)
	case n == "stone" || n == "smooth_stone":
		return rgba(128, 128, 128)
	case strings.Contains(n, "cobblestone"):
		return rgba(110, 110, 110)
	case strings.Contains(n, "stone_brick") || strings.Contains(n, "deepslate") || n == "tuff" || n == "andesite" || n == "diorite" || n == "granite":
		return rgba(120, 118, 116)
	case n == "bedrock":
		return rgba(52, 52, 52)
	case strings.Contains(n, "snow") || n == "ice" || strings.Contains(n, "_ice"):
		return rgba(238, 246, 250)
	case strings.Contains(n, "glass"):
		return rgba(190, 225, 235)
	case strings.Contains(n, "torch") || strings.Contains(n, "lantern") || strings.Contains(n, "glowstone") || strings.Contains(n, "shroomlight"):
		return rgba(255, 205, 80)
	case n == "tnt":
		return rgba(219, 68, 32)
	case strings.Contains(n, "chest") || strings.Contains(n, "barrel") || strings.Contains(n, "shulker"):
		return rgba(168, 124, 52)
	case n == "crafting_table" || n == "furnace" || n == "blast_furnace" || n == "smoker" || n == "composter" || n == "lectern":
		return rgba(140, 108, 72)
	case strings.Contains(n, "bed"):
		return rgba(180, 60, 60)
	case strings.Contains(n, "wool") || strings.Contains(n, "carpet"):
		return rgba(210, 210, 210)
	case strings.Contains(n, "terracotta"):
		return rgba(152, 94, 68)
	case strings.Contains(n, "netherrack"):
		return rgba(112, 52, 48)
	case strings.Contains(n, "nether_brick"):
		return rgba(66, 32, 36)
	case strings.Contains(n, "basalt") || strings.Contains(n, "blackstone"):
		return rgba(58, 54, 60)
	case strings.Contains(n, "soul_sand") || strings.Contains(n, "soul_soil"):
		return rgba(84, 64, 56)
	case strings.Contains(n, "crimson") || strings.Contains(n, "warped"):
		return rgba(140, 60, 80)
	case n == "end_stone":
		return rgba(220, 226, 165)
	case strings.Contains(n, "obsidian") || strings.Contains(n, "end_portal"):
		return rgba(32, 24, 52)
	case strings.Contains(n, "purpur"):
		return rgba(170, 128, 170)
	case strings.Contains(n, "quartz"):
		return rgba(232, 226, 216)
	case strings.Contains(n, "gold"):
		return rgba(250, 210, 60)
	case strings.Contains(n, "iron"):
		return rgba(216, 216, 216)
	case strings.Contains(n, "diamond"):
		return rgba(110, 230, 220)
	case strings.Contains(n, "emerald"):
		return rgba(70, 210, 110)
	case strings.Contains(n, "redstone"):
		return rgba(200, 40, 36)
	case strings.Contains(n, "copper"):
		return rgba(198, 120, 88)
	case strings.Contains(n, "amethyst"):
		return rgba(160, 110, 220)
	case strings.Contains(n, "clay"):
		return rgba(158, 164, 178)
	case strings.Contains(n, "gravel"):
		return rgba(130, 124, 120)
	case strings.Contains(n, "flower") || strings.Contains(n, "tulip") || n == "poppy" || n == "dandelion" || strings.Contains(n, "orchid") || strings.Contains(n, "bluet") || strings.Contains(n, "allium"):
		return rgba(230, 90, 140)
	case strings.Contains(n, "grass") || strings.Contains(n, "fern") || strings.Contains(n, "sapling") || strings.Contains(n, "bush") || strings.Contains(n, "vine") || strings.Contains(n, "moss") || strings.Contains(n, "kelp") || strings.Contains(n, "seagrass") || strings.Contains(n, "lily"):
		return rgba(86, 150, 60)
	case strings.Contains(n, "mushroom"):
		return rgba(170, 80, 70)
	case strings.Contains(n, "coral"):
		return rgba(240, 120, 160)
	case strings.Contains(n, "rail"):
		return rgba(150, 140, 130)
	case strings.Contains(n, "lever") || strings.Contains(n, "button") || strings.Contains(n, "pressure_plate"):
		return rgba(160, 150, 140)
	default:
		return rgba(150, 140, 160)
	}
}

func entityColor(typ string) color.RGBA {
	switch {
	case strings.Contains(typ, "villager"):
		return rgba(150, 110, 70)
	case strings.Contains(typ, "creeper"):
		return rgba(70, 200, 70)
	case strings.Contains(typ, "skeleton"):
		return rgba(230, 230, 230)
	case strings.Contains(typ, "zombie"):
		return rgba(70, 140, 90)
	case strings.Contains(typ, "pig"):
		return rgba(240, 160, 180)
	case strings.Contains(typ, "player"):
		return rgba(60, 200, 255)
	case strings.Contains(typ, "item"):
		return rgba(255, 230, 90)
	case strings.Contains(typ, "arrow"):
		return rgba(255, 255, 255)
	case strings.Contains(typ, "tnt"):
		return rgba(255, 60, 40)
	default:
		return rgba(255, 140, 60)
	}
}

func fillRect(img *image.RGBA, x0, y0, x1, y1 int, c color.RGBA) {
	b := img.Bounds()
	if x0 < b.Min.X {
		x0 = b.Min.X
	}
	if y0 < b.Min.Y {
		y0 = b.Min.Y
	}
	if x1 > b.Max.X {
		x1 = b.Max.X
	}
	if y1 > b.Max.Y {
		y1 = b.Max.Y
	}
	for y := y0; y < y1; y++ {
		for x := x0; x < x1; x++ {
			img.SetRGBA(x, y, c)
		}
	}
}

func drawText(img *image.RGBA, x, y int, s string, c color.RGBA) {
	d := &font.Drawer{
		Dst:  img,
		Src:  image.NewUniform(c),
		Face: basicfont.Face7x13,
		Dot:  fixed.P(x, y),
	}
	d.DrawString(s)
}

func savePNG(path string, img image.Image) error {
	f, err := os.Create(path)
	if err != nil {
		return err
	}
	defer f.Close()
	return png.Encode(f, img)
}

// snapshot renders top/section/fpv/hud (+skin when known) for a
// label and records stats. Called from the step runner goroutine.
func (r *stepRunner) snapshot(label string) {
	start := time.Now()
	// Copy inventory + skin under st.mu first (lock order st->gfx;
	// never hold gfx while taking st).
	var inv []gfxInvSlot
	var containerInv []gfxInvSlot
	var skinData, capeData []byte
	var skinW, skinH, capeW, capeH int
	r.st.mu.Lock()
	for key, content := range r.st.invContents {
		slots := make([]gfxInvSlot, len(content))
		for i, it := range content {
			slots[i] = gfxInvSlot{r.st.itemNames[it.Stack.NetworkID], int(it.Stack.Count)}
		}
		if key>>8 == 0 && len(content) == 36 {
			inv = slots
		} else if len(content) > 0 {
			containerInv = slots
		}
	}
	for _, o := range r.st.skinObs {
		if len(o.skin.SkinData) > 0 {
			skinData = append([]byte(nil), o.skin.SkinData...)
			skinW, skinH = int(o.skin.SkinImageWidth), int(o.skin.SkinImageHeight)
			capeData = append([]byte(nil), o.skin.CapeData...)
			capeW, capeH = int(o.skin.CapeImageWidth), int(o.skin.CapeImageHeight)
		}
	}
	creativeItems := r.st.creativeItems
	craftingRecipes := r.st.craftingRecipes
	availableCmds := r.st.availableCmds
	r.st.mu.Unlock()

	g := r.st.gfx
	g.mu.Lock()
	defer g.mu.Unlock()
	if !g.enabled {
		return
	}
	focus := g.playerPos
	if focus == (mgl32.Vec3{}) {
		focus = r.pos
	}
	var files []string
	render := func(suffix string, img *image.RGBA) {
		name := label + "-" + suffix + ".png"
		if err := savePNG(filepath.Join(g.outDir, name), img); err != nil {
			fmt.Println("GFX snapshot save error:", err)
			return
		}
		files = append(files, name)
	}
	render("top", g.renderTop(focus, label))
	render("section", g.renderSection(focus, label))
	render("fpv", g.renderFPV(focus, label, inv))
	render("hud", g.renderHUD(label, inv, containerInv, creativeItems, craftingRecipes, availableCmds))
	if len(skinData) > 0 && skinW > 0 {
		render("skin", renderSkin(skinData, skinW, skinH, capeData, capeW, capeH))
	}
	// Nearby stats for the report.
	topCount := map[string]int{}
	fx, fz := int32(math.Floor(float64(focus[0]))), int32(math.Floor(float64(focus[2])))
	for dx := int32(-16); dx <= 16; dx++ {
		for dz := int32(-16); dz <= 16; dz++ {
			if s, ok := g.surface[[3]int32{g.dimension, fx + dx, fz + dz}]; ok {
				topCount[g.blockName(s.hash)]++
			}
		}
	}
	var tops []string
	for name, n := range topCount {
		tops = append(tops, fmt.Sprintf("%s x%d", name, n))
	}
	sort.Slice(tops, func(i, j int) bool { return tops[i] > tops[j] })
	if len(tops) > 8 {
		tops = tops[:8]
	}
	live := 0
	entTypes := map[string]int{}
	for _, e := range g.entities {
		if e.dead {
			continue
		}
		live++
		if math.Abs(float64(e.pos[0]-focus[0])) < 64 && math.Abs(float64(e.pos[2]-focus[2])) < 64 {
			entTypes[e.typ]++
		}
	}
	var ents []string
	for t, n := range entTypes {
		ents = append(ents, fmt.Sprintf("%s x%d", t, n))
	}
	sort.Strings(ents)
	info := gfxSnapshotInfo{
		Label: label, At: time.Now().Format(time.RFC3339),
		Dimension: g.dimension, PlayerPos: focus,
		Chunks: len(g.chunks), Blocks: len(g.blocks), Entities: live,
		Health: g.health, Gamemode: g.gamemode,
		RenderMs: time.Since(start).Milliseconds(), Files: files,
		TopBlocks: tops, EntityTypes: ents,
	}
	g.snapshots = append(g.snapshots, info)
	fmt.Printf("GFX snapshot %s dim=%d pos=%.1f,%.1f,%.1f chunks=%d blocks=%d entities=%d render=%dms files=%v\n",
		label, info.Dimension, focus[0], focus[1], focus[2],
		info.Chunks, info.Blocks, live, info.RenderMs, files)
}

func (g *gfxState) header(img *image.RGBA, label, view string, focus mgl32.Vec3) {
	fillRect(img, 0, 0, img.Bounds().Dx(), 34, rgba(18, 18, 24))
	drawText(img, 8, 14, fmt.Sprintf("%s %s dim=%d pos=%.1f,%.1f,%.1f yaw=%.0f pitch=%.0f",
		label, view, g.dimension, focus[0], focus[1], focus[2], g.playerYaw, g.playerPitch), rgba(255, 255, 255))
	note := "headless packet render - colour palette, not Bedrock animation"
	if g.textures != nil {
		note = "headless packet render - local vanilla textures, not Bedrock animation/lighting"
	}
	drawText(img, 8, 28, note, rgba(170, 180, 200))
}

func (g *gfxState) renderTop(focus mgl32.Vec3, label string) *image.RGBA {
	const W, H, radius, scale = 768, 800, 64, 6
	img := image.NewRGBA(image.Rect(0, 0, W, H))
	fillRect(img, 0, 0, W, H, rgba(24, 28, 40)) // unloaded
	fx, fz := int32(math.Floor(float64(focus[0]))), int32(math.Floor(float64(focus[2])))
	for dz := int32(-radius); dz < radius; dz++ {
		for dx := int32(-radius); dx < radius; dx++ {
			x, z := fx+dx, fz+dz
			px, py := int(dx+radius)*scale, 34+int(dz+radius)*scale
			s, ok := g.surface[[3]int32{g.dimension, x, z}]
			if !ok {
				if g.chunks[[3]int32{g.dimension, x >> 4, z >> 4}] {
					fillRect(img, px, py, px+scale, py+scale, rgba(70, 80, 100)) // loaded, all air
				}
				continue
			}
			name := g.blockName(s.hash)
			// Height shading relative to player feet.
			f := 0.72 + float64(s.y-int32(focus[1]))*0.012
			if f < 0.45 {
				f = 0.45
			}
			if f > 1.25 {
				f = 1.25
			}
			if g.textures != nil {
				if _, ok := g.textures.average(name, 1); ok {
					for ty := 0; ty < scale; ty++ {
						for tx := 0; tx < scale; tx++ {
							c, _ := g.textures.sample(name, 1, float64(tx)/scale, float64(ty)/scale)
							img.SetRGBA(px+tx, py+ty, shade(c, f))
						}
					}
					continue
				}
			}
			fillRect(img, px, py, px+scale, py+scale, shade(blockColor(name, s.hash), f))
		}
	}
	// Chunk grid.
	for i := 0; i <= 2*radius; i += 16 {
		off := (i - int(fx&15)) * scale
		if off >= 0 && off < W {
			fillRect(img, off, 34, off+1, H, rgba(0, 0, 0))
		}
		offz := 34 + (i-int(fz&15))*scale
		if offz >= 34 && offz < H {
			fillRect(img, 0, offz, W, offz+1, rgba(0, 0, 0))
		}
	}
	// Entities + player.
	for _, e := range g.entities {
		if e.dead {
			continue
		}
		dx, dz := float64(e.pos[0])-float64(focus[0]), float64(e.pos[2])-float64(focus[2])
		if math.Abs(dx) >= radius || math.Abs(dz) >= radius {
			continue
		}
		px, py := int((dx+radius)*scale), 34+int((dz+radius)*scale)
		fillRect(img, px-3, py-3, px+4, py+4, entityColor(e.typ))
		drawText(img, px+5, py+4, shortEntity(e.typ), rgba(255, 255, 255))
	}
	cx, cy := W/2, 34+(H-34)/2
	fillRect(img, cx-4, cy-4, cx+5, cy+5, rgba(255, 255, 255))
	fillRect(img, cx-2, cy-2, cx+3, cy+3, rgba(60, 200, 255))
	// Facing tick (yaw 0 = +z/south, 90 = -x/west).
	yaw := float64(g.playerYaw) * math.Pi / 180
	tx, ty := cx+int(-math.Sin(yaw)*22), cy+int(math.Cos(yaw)*22)
	fillRect(img, tx-2, ty-2, tx+3, ty+3, rgba(255, 80, 80))
	drawText(img, W-30, 48, "N", rgba(255, 255, 255))
	g.header(img, label, "TOP-DOWN 128x128", focus)
	return img
}

func shortEntity(typ string) string {
	typ = strings.TrimPrefix(typ, "minecraft:")
	if len(typ) > 14 {
		typ = typ[:14]
	}
	return typ
}

func (g *gfxState) renderSection(focus mgl32.Vec3, label string) *image.RGBA {
	const W, H, radius, scale = 768, 560, 64, 6
	img := image.NewRGBA(image.Rect(0, 0, W, H))
	sky := rgba(135, 190, 235)
	if g.dimension == 1 {
		sky = rgba(70, 30, 28)
	} else if g.dimension == 2 {
		sky = rgba(24, 20, 40)
	}
	fillRect(img, 0, 0, W, H, sky)
	fx, fz := int32(math.Floor(float64(focus[0]))), int32(math.Floor(float64(focus[2])))
	topY := int32(focus[1]) + 32
	for dx := int32(-radius); dx < radius; dx++ {
		x := fx + dx
		px := int(dx+radius) * scale
		loaded := g.chunks[[3]int32{g.dimension, x >> 4, fz >> 4}]
		if !loaded {
			fillRect(img, px, 34, px+scale, H, rgba(24, 28, 40))
			continue
		}
		for row := 0; row < (H-34)/scale; row++ {
			y := topY - int32(row)
			hash, ok := g.blocks[[4]int32{g.dimension, x, y, fz}]
			if !ok {
				continue
			}
			name := g.blockName(hash)
			f := 1.0
			if y < int32(focus[1])-8 {
				f = 0.75
			}
			if g.textures != nil {
				if _, ok := g.textures.average(name, 0); ok {
					for ty := 0; ty < scale; ty++ {
						for tx := 0; tx < scale; tx++ {
							c, _ := g.textures.sample(name, 0, float64(tx)/scale, float64(ty)/scale)
							img.SetRGBA(px+tx, 34+row*scale+ty, shade(c, f))
						}
					}
					continue
				}
			}
			fillRect(img, px, 34+row*scale, px+scale, 34+(row+1)*scale, shade(blockColor(name, hash), f))
		}
	}
	// Player + entities near the slice.
	py := 34 + int(topY-int32(focus[1]))*scale
	fillRect(img, W/2-3, py-12, W/2+4, py, rgba(60, 200, 255))
	for _, e := range g.entities {
		if e.dead || math.Abs(float64(e.pos[2]-focus[2])) > 4 {
			continue
		}
		dx := float64(e.pos[0]) - float64(focus[0])
		if math.Abs(dx) >= radius {
			continue
		}
		ex := int((dx + radius) * scale)
		ey := 34 + int(float64(topY)-float64(e.pos[1]))*scale
		fillRect(img, ex-3, ey-10, ex+4, ey, entityColor(e.typ))
		drawText(img, ex+5, ey, shortEntity(e.typ), rgba(255, 255, 255))
	}
	// Y labels every 16.
	for y := topY - topY%16; y > topY-96; y -= 16 {
		row := int(topY - y)
		drawText(img, 4, 34+row*scale+10, fmt.Sprintf("y=%d", y), rgba(255, 255, 255))
	}
	g.header(img, label, fmt.Sprintf("SECTION z=%d", fz), focus)
	return img
}

// renderFPV: per-pixel voxel DDA raycast from the eye.
func (g *gfxState) renderFPV(focus mgl32.Vec3, label string, inv []gfxInvSlot) *image.RGBA {
	const W, H = 640, 420
	img := image.NewRGBA(image.Rect(0, 0, W, H))
	eye := [3]float64{float64(focus[0]), float64(focus[1]) + 1.621, float64(focus[2])}
	yaw := float64(g.playerYaw) * math.Pi / 180
	pitch := (float64(g.playerPitch) + 18) * math.Pi / 180 // QA tilt down so terrain reads
	// Bedrock yaw 0=+z, 90=-x; pitch positive = looking down.
	fwd := [3]float64{-math.Sin(yaw) * math.Cos(pitch), -math.Sin(pitch), math.Cos(yaw) * math.Cos(pitch)}
	right := [3]float64{-math.Cos(yaw), 0, -math.Sin(yaw)}
	up := [3]float64{
		right[1]*fwd[2] - right[2]*fwd[1],
		right[2]*fwd[0] - right[0]*fwd[2],
		right[0]*fwd[1] - right[1]*fwd[0],
	}
	// Local block cache (nearby chunks only): raycasting against
	// the global multi-million-entry map was the render bottleneck.
	local := map[[3]int32]int32{}
	fcx, fcz := int32(focus[0])>>4, int32(focus[2])>>4
	for ccx := fcx - 5; ccx <= fcx+5; ccx++ {
		for ccz := fcz - 5; ccz <= fcz+5; ccz++ {
			for _, key := range g.chunkBlocks[[3]int32{g.dimension, ccx, ccz}] {
				local[[3]int32{key[1], key[2], key[3]}] = g.blocks[key]
			}
		}
	}
	tanF := math.Tan(35 * math.Pi / 180) // 70deg vertical FOV
	aspect := float64(W) / float64(H)
	skyTop, skyBot := rgba(110, 170, 235), rgba(190, 220, 245)
	if g.dimension == 1 {
		skyTop, skyBot = rgba(60, 24, 22), rgba(110, 48, 36)
	} else if g.dimension == 2 {
		skyTop, skyBot = rgba(10, 8, 24), rgba(36, 28, 58)
	}
	for py := 34; py < H-46; py++ {
		v := (1 - 2*float64(py-34)/float64(H-80)) * tanF
		for px := 0; px < W; px++ {
			u := (2*float64(px)/float64(W) - 1) * tanF * aspect
			dir := [3]float64{
				fwd[0] + right[0]*u + up[0]*v,
				fwd[1] + right[1]*u + up[1]*v,
				fwd[2] + right[2]*u + up[2]*v,
			}
			l := math.Sqrt(dir[0]*dir[0] + dir[1]*dir[1] + dir[2]*dir[2])
			dir[0], dir[1], dir[2] = dir[0]/l, dir[1]/l, dir[2]/l
			hash, dist, face, u, v, ok := g.raycast(local, eye, dir, 72)
			if !ok {
				t := float64(py-34) / float64(H-80)
				img.SetRGBA(px, py, rgba(
					uint8(float64(skyTop.R)*(1-t)+float64(skyBot.R)*t),
					uint8(float64(skyTop.G)*(1-t)+float64(skyBot.G)*t),
					uint8(float64(skyTop.B)*(1-t)+float64(skyBot.B)*t)))
				continue
			}
			name := g.blockName(hash)
			c := blockColor(name, hash)
			if g.textures != nil {
				tface := 0
				if face == 1 {
					tface = 1
				}
				if tc, tok := g.textures.sample(name, tface, u, v); tok {
					c = tc
				}
			}
			f := 1.0
			switch face {
			case 0:
				f = 0.78 // x faces
			case 1:
				f = 1.0 // top/bottom
			case 2:
				f = 0.88 // z faces
			}
			f *= 1 - math.Min(dist/90, 0.45) // distance dimming, not fog
			img.SetRGBA(px, py, shade(c, f))
		}
	}
	// Entity billboards (boxes, not models).
	for _, e := range g.entities {
		if e.dead {
			continue
		}
		rel := [3]float64{float64(e.pos[0]) - eye[0], float64(e.pos[1]) + 0.9 - eye[1], float64(e.pos[2]) - eye[2]}
		depth := rel[0]*fwd[0] + rel[1]*fwd[1] + rel[2]*fwd[2]
		if depth < 0.5 || depth > 64 {
			continue
		}
		xc := rel[0]*right[0] + rel[1]*right[1] + rel[2]*right[2]
		yc := rel[0]*up[0] + rel[1]*up[1] + rel[2]*up[2]
		sx := int((xc/(depth*tanF*aspect)*0.5 + 0.5) * W)
		sy := 34 + int((0.5-yc/(depth*tanF)*0.5)*float64(H-80))
		size := int(220 / depth)
		if e.typ == "minecraft:item" {
			size /= 3
		}
		if size < 4 {
			size = 4
		}
		if size > 64 {
			size = 64
		}
		fillRect(img, sx-size/3, sy-size/2, sx+size/3, sy+size/2, entityColor(e.typ))
		drawText(img, sx-size/3, sy-size/2-2, shortEntity(e.typ), rgba(255, 255, 255))
	}
	// Crosshair + HUD strip.
	fillRect(img, W/2-8, H/2-1, W/2+9, H/2+1, rgba(255, 255, 255))
	fillRect(img, W/2-1, H/2-8, W/2+1, H/2+9, rgba(255, 255, 255))
	g.drawHUDStrip(img, inv)
	g.header(img, label, "FIRST-PERSON-ISH RAYCAST", focus)
	return img
}

func (g *gfxState) raycast(local map[[3]int32]int32, eye, dir [3]float64, maxDist float64) (int32, float64, int, float64, float64, bool) {
	// Amanatides & Woo voxel traversal. Returns hash, distance,
	// face axis (0=x,1=y,2=z) and texture UV of the hit point.
	cell := [3]int32{int32(math.Floor(eye[0])), int32(math.Floor(eye[1])), int32(math.Floor(eye[2]))}
	step := [3]int32{1, 1, 1}
	tDelta := [3]float64{}
	tMax := [3]float64{}
	for i := 0; i < 3; i++ {
		if dir[i] < 0 {
			step[i] = -1
		}
		if dir[i] == 0 {
			tDelta[i] = math.Inf(1)
			tMax[i] = math.Inf(1)
			continue
		}
		tDelta[i] = math.Abs(1 / dir[i])
		frac := eye[i] - math.Floor(eye[i])
		if step[i] > 0 {
			tMax[i] = (1 - frac) * tDelta[i]
		} else {
			tMax[i] = frac * tDelta[i]
		}
	}
	face := 1
	t := 0.0
	for t <= maxDist {
		if hash, ok := local[cell]; ok {
			name := g.blockName(hash)
			// Skip small plants/torches so terrain reads clearly.
			if !strings.Contains(name, "torch") && !strings.Contains(name, "flower") {
				hit := [3]float64{eye[0] + dir[0]*t, eye[1] + dir[1]*t, eye[2] + dir[2]*t}
				frac := func(v float64) float64 { return v - math.Floor(v) }
				var u, v float64
				switch face {
				case 0:
					u, v = frac(hit[2]), 1-frac(hit[1])
				case 1:
					u, v = frac(hit[0]), frac(hit[2])
				default:
					u, v = frac(hit[0]), 1-frac(hit[1])
				}
				return hash, t, face, u, v, true
			}
		}
		if tMax[0] < tMax[1] && tMax[0] < tMax[2] {
			cell[0] += step[0]
			t = tMax[0]
			tMax[0] += tDelta[0]
			face = 0
		} else if tMax[1] < tMax[2] {
			cell[1] += step[1]
			t = tMax[1]
			tMax[1] += tDelta[1]
			face = 1
		} else {
			cell[2] += step[2]
			t = tMax[2]
			tMax[2] += tDelta[2]
			face = 2
		}
	}
	return 0, t, face, 0, 0, false
}

func (g *gfxState) drawHUDStrip(img *image.RGBA, inv []gfxInvSlot) {
	W, H := img.Bounds().Dx(), img.Bounds().Dy()
	fillRect(img, 0, H-46, W, H, rgba(18, 18, 24))
	// Hearts (health/2) + hunger.
	hearts := int(math.Ceil(float64(g.health) / 2))
	for i := 0; i < 10; i++ {
		c := rgba(70, 30, 30)
		if i < hearts {
			c = rgba(230, 50, 60)
		}
		fillRect(img, 10+i*16, H-40, 22+i*16, H-28, c)
	}
	hunger := g.attrs["minecraft:player.hunger"]
	for i := 0; i < 10; i++ {
		c := rgba(70, 55, 35)
		if float32(i) < hunger/2 {
			c = rgba(200, 140, 70)
		}
		fillRect(img, W-170+i*16, H-40, W-158+i*16, H-28, c)
	}
	// Hotbar slots 0-8.
	for i := 0; i < 9; i++ {
		x := W/2 - 9*22/2 + i*22
		fillRect(img, x, H-24, x+20, H-4, rgba(50, 50, 60))
		if i < len(inv) && inv[i].name != "" {
			drawText(img, x+2, H-12, fmt.Sprintf("%d", inv[i].count), rgba(255, 255, 120))
			initial := strings.TrimPrefix(inv[i].name, "minecraft:")
			if len(initial) > 2 {
				initial = initial[:2]
			}
			drawText(img, x+2, H-16, initial, rgba(255, 255, 255))
		}
	}
	drawText(img, 10, H-8, fmt.Sprintf("hp=%.0f hunger=%.0f xp=%.2f lvl=%.0f gm=%d t=%d",
		g.health, hunger, g.attrs["minecraft:player.experience"],
		g.attrs["minecraft:player.level"], g.gamemode, g.worldTime), rgba(220, 225, 235))
}

func (g *gfxState) renderHUD(label string, inv, containerInv []gfxInvSlot,
	creativeItems, craftingRecipes, availableCmds int) *image.RGBA {
	const W, H = 768, 560
	img := image.NewRGBA(image.Rect(0, 0, W, H))
	fillRect(img, 0, 0, W, H, rgba(30, 32, 42))
	g.header(img, label, "HUD / INVENTORY", g.playerPos)
	y := 58
	line := func(s string, c color.RGBA) {
		drawText(img, 16, y, s, c)
		y += 18
	}
	white, dim := rgba(240, 240, 245), rgba(170, 180, 200)
	line(fmt.Sprintf("health=%.1f hunger=%.1f saturation=%.1f absorption=%.1f",
		g.health, g.attrs["minecraft:player.hunger"],
		g.attrs["minecraft:player.saturation"], g.attrs["minecraft:absorption"]), white)
	line(fmt.Sprintf("xp=%.3f level=%.0f gamemode=%d dimension=%d worldTime=%d abilitiesPkts=%d",
		g.attrs["minecraft:player.experience"], g.attrs["minecraft:player.level"],
		g.gamemode, g.dimension, g.worldTime, g.abilities), white)
	line(fmt.Sprintf("cmds=%d creative=%d recipes=%d chunks=%d blocks=%d BEs=%d",
		availableCmds, creativeItems, craftingRecipes, len(g.chunks), len(g.blocks), len(g.blockEnts)), dim)
	if g.title != "" {
		line("title: "+g.title, white)
	}
	if g.boss != "" {
		line("boss: "+g.boss, white)
	}
	if len(g.effects) > 0 {
		line("effects: "+strings.Join(g.effects, "; "), dim)
	}
	y += 8
	drawText(img, 16, y, "INVENTORY (36)  hotbar = first row", white)
	y += 8
	g.drawInvGrid(img, 16, y, inv, 9)
	y += 4*54 + 16
	if len(containerInv) > 0 {
		drawText(img, 16, y, fmt.Sprintf("OPEN CONTAINER (%d slots)", len(containerInv)), white)
		y += 8
		g.drawInvGrid(img, 16, y, containerInv, 9)
	}
	// Entity list right side.
	ex := 520
	drawText(img, ex, 58, "ENTITIES LIVE", white)
	ey := 76
	var ents []*gfxEntity
	for _, e := range g.entities {
		if !e.dead {
			ents = append(ents, e)
		}
	}
	sort.Slice(ents, func(i, j int) bool { return ents[i].typ < ents[j].typ })
	for _, e := range ents {
		if ey > H-20 {
			break
		}
		fillRect(img, ex, ey-9, ex+10, ey+1, entityColor(e.typ))
		drawText(img, ex+14, ey, fmt.Sprintf("%s %.0f,%.0f,%.0f mv=%d",
			shortEntity(e.typ), e.pos[0], e.pos[1], e.pos[2], e.moves), dim)
		ey += 16
	}
	return img
}

func (g *gfxState) drawInvGrid(img *image.RGBA, x0, y0 int, inv []gfxInvSlot, cols int) {
	for i, slot := range inv {
		x := x0 + (i%cols)*54
		y := y0 + (i/cols)*54
		fillRect(img, x, y, x+50, y+50, rgba(52, 54, 66))
		if slot.name == "" {
			continue
		}
		if g.textures != nil {
			icon := g.textures.itemIcon(slot.name)
			if icon == nil {
				icon = g.textures.blockTexture(slot.name, 0) // block items
			}
			if icon != nil {
				for iy := 0; iy < 32; iy++ {
					for ix := 0; ix < 32; ix++ {
						c := icon.RGBAAt(ix/2, iy/2)
						if c.A > 16 {
							img.SetRGBA(x+9+ix, y+2+iy, c)
						}
					}
				}
			}
		}
		name := strings.TrimPrefix(slot.name, "minecraft:")
		// Wrap at 7 chars.
		for row := 0; row < 3 && len(name) > 0; row++ {
			n := 7
			if len(name) < n {
				n = len(name)
			}
			drawText(img, x+3, y+13+row*13, name[:n], rgba(255, 255, 255))
			name = name[n:]
		}
		drawText(img, x+34, y+46, fmt.Sprintf("x%d", slot.count), rgba(255, 255, 120))
	}
}

func renderSkin(skin []byte, w, h int, cape []byte, cw, ch int) *image.RGBA {
	const scale = 6
	W := w*scale + 16
	if cw > 0 {
		W += cw*scale + 16
	}
	H := h*scale + 50
	img := image.NewRGBA(image.Rect(0, 0, W, H))
	fillRect(img, 0, 0, W, H, rgba(30, 32, 42))
	drawText(img, 8, 16, fmt.Sprintf("RELAYED SKIN %dx%d + CAPE %dx%d (raw pixels)", w, h, cw, ch), rgba(255, 255, 255))
	blit := func(data []byte, dw, dh, ox int) {
		for y := 0; y < dh; y++ {
			for x := 0; x < dw; x++ {
				i := (y*dw + x) * 4
				if i+3 >= len(data) {
					return
				}
				c := color.RGBA{data[i], data[i+1], data[i+2], 255}
				if data[i+3] == 0 {
					c = rgba(255, 0, 255) // transparent = magenta flag
				}
				fillRect(img, ox+x*scale, 24+y*scale, ox+(x+1)*scale, 24+(y+1)*scale, c)
			}
		}
	}
	blit(skin, w, h, 8)
	if cw > 0 && len(cape) > 0 {
		blit(cape, cw, ch, 16+w*scale)
	}
	return img
}
