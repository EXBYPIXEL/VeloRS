package main

// Wave-2 graphical QA matrix expansion (072-wave2-D).
//
// New stages, smallest -> largest, all driven through the same
// headless packet client as graphical.go (NOT the Bedrock
// renderer; phone stays ground truth):
//
//	survival    attrs/hunger/XP/effect/armor/spectator/sleep
//	containers  barrel/shulker/ender/hopper/dispenser/dropper/
//	            trapped/double chest + station opens + transfers
//	furnace     furnace/blast/smoker load -> smelt -> result,
//	            ContainerSetData progress bars
//	enchant     enchanting options packet, /enchant NBT,
//	            anvil + grindstone previews
//	species     per-species summon/move/death/loot rows
//	redstone    lever/wire/lamp, repeater, comparator, piston,
//	            dispenser fire, hopper transfer
//	structures  /locate every structure + teleport to nearest 3
//	portal      obsidian frame + fire -> portal blocks -> travel
//	multiplayer second real client: AddPlayer/skin/chat/move,
//	            disconnect + reconnect inventory persistence
//
// Every check asserts vanilla behaviour; a FAIL here is a bug
// report with packet evidence, not a test to soften. Stage ids
// plug into -gfx-only / GFX_ONLY like the wave-1 stages.

import (
	"fmt"
	"log/slog"
	"math"
	"sort"
	"strings"
	"sync"
	"time"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/login"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// --- shared helpers ---

func (r *stepRunner) cmdMark() int {
	r.st.mu.Lock()
	defer r.st.mu.Unlock()
	return len(r.st.cmdOutputs)
}

// cmdOutSince returns command outputs after mark containing sub.
func (r *stepRunner) cmdOutSince(mark int, sub string) []string {
	r.st.mu.Lock()
	defer r.st.mu.Unlock()
	var out []string
	for i, o := range r.st.cmdOutputs {
		if i >= mark && strings.Contains(o, sub) {
			out = append(out, o)
		}
	}
	return out
}

func (r *stepRunner) waitCmdOut(mark int, sub string, timeout time.Duration) (string, bool) {
	deadline := time.Now().Add(timeout)
	for time.Now().Before(deadline) {
		if outs := r.cmdOutSince(mark, sub); len(outs) > 0 {
			return outs[0], true
		}
		time.Sleep(100 * time.Millisecond)
	}
	return "", false
}

// openBlockAt clicks a block and waits for its ContainerOpen.
func (r *stepRunner) openBlockAt(pos protocol.BlockPos) (containerOpen, bool) {
	r.st.mu.Lock()
	before := len(r.st.containerOpens)
	r.st.mu.Unlock()
	r.useItem(protocol.UseItemActionClickBlock, pos, 1)
	var got containerOpen
	ok := r.waitFor(fmt.Sprintf("ContainerOpen %v", pos), 4*time.Second, func(st *state) bool {
		for i := before; i < len(st.containerOpens); i++ {
			if st.containerOpens[i].pos == pos {
				got = st.containerOpens[i]
				return true
			}
		}
		return false
	})
	if ok {
		time.Sleep(450 * time.Millisecond) // content sync lands
	}
	return got, ok
}

// containerGrid returns the last multi-slot content for a window.
func (r *stepRunner) containerGrid(window byte) ([]protocol.ItemInstance, byte, bool) {
	r.st.mu.Lock()
	defer r.st.mu.Unlock()
	grid, ok := r.st.contByWindow[uint32(window)]
	return append([]protocol.ItemInstance(nil), grid...), r.st.contKindWindow[uint32(window)], ok
}

func (r *stepRunner) gridSummary(window byte) (slots, filled int, items string) {
	grid, _, ok := r.containerGrid(window)
	if !ok {
		return 0, 0, "no-content"
	}
	var parts []string
	r.st.mu.Lock()
	for i, it := range grid {
		if it.Stack.NetworkID != 0 && it.Stack.Count > 0 {
			filled++
			parts = append(parts, fmt.Sprintf("%d:%s x%d", i, r.st.itemNames[it.Stack.NetworkID], it.Stack.Count))
		}
	}
	r.st.mu.Unlock()
	return len(grid), filled, strings.Join(parts, " ")
}

// stationSlot reads one sub-container slot (furnace ingredient,
// enchant input, ...) from the synced contents.
func (r *stepRunner) stationSlot(window, container, slot byte) (string, int, bool) {
	r.st.mu.Lock()
	defer r.st.mu.Unlock()
	if content, ok := r.st.invContents[uint32(window)<<8|uint32(container)]; ok && int(slot) < len(content) {
		it := content[slot]
		return r.st.itemNames[it.Stack.NetworkID], int(it.Stack.Count), it.Stack.NetworkID != 0
	}
	if it, ok := r.st.slotItems[fmt.Sprintf("%d/%d/%d", window, container, slot)]; ok {
		return r.st.itemNames[it.Stack.NetworkID], int(it.Stack.Count), it.Stack.NetworkID != 0
	}
	return "", 0, false
}

// moveInvTo moves count of item name from player inventory into a
// container slot; returns the stack-request response.
func (r *stepRunner) moveInvTo(desc, name string, count int, container, slot byte) *stackResp {
	src, _, id, ok := r.invSlot(name, count)
	if !ok {
		fmt.Printf("GFX2 moveInvTo %s: %s x%d not in inventory\n", desc, name, count)
		return nil
	}
	return r.sendRequest(desc, moveAction(byte(count),
		slotInfo(cCombined, src, id), slotInfo(container, slot, 0)))
}

func respOK(resp *stackResp) bool { return resp != nil && resp.status == 0 }

// blockAt reads the decoded world model at a position.
func (r *stepRunner) blockAt(x, y, z int) (string, string, bool) {
	g := r.st.gfx
	g.mu.Lock()
	defer g.mu.Unlock()
	hash, ok := g.blocks[[4]int32{g.dimension, int32(x), int32(y), int32(z)}]
	if !ok {
		return "minecraft:air", "", false
	}
	states := ""
	if d, ok := g.registry[hash]; ok {
		states = d.states
	}
	return g.blockName(hash), states, true
}

func (r *stepRunner) waitBlock(desc string, x, y, z int, timeout time.Duration, pred func(name, states string) bool) bool {
	deadline := time.Now().Add(timeout)
	for time.Now().Before(deadline) {
		name, states, _ := r.blockAt(x, y, z)
		if pred(name, states) {
			return true
		}
		time.Sleep(120 * time.Millisecond)
	}
	name, states, _ := r.blockAt(x, y, z)
	fmt.Printf("GFX2 waitBlock timeout %s at %d,%d,%d = %s [%s]\n", desc, x, y, z, name, states)
	return false
}

// entitySnapshot returns live entities of a type from the model.
func (r *stepRunner) entitiesOfType(typ string) []*gfxEntity {
	g := r.st.gfx
	g.mu.Lock()
	defer g.mu.Unlock()
	var out []*gfxEntity
	for _, e := range g.entities {
		if e.typ == typ && !e.dead {
			cp := *e
			out = append(out, &cp)
		}
	}
	return out
}

func (r *stepRunner) attrsDump() (map[string]float32, string) {
	g := r.st.gfx
	g.mu.Lock()
	defer g.mu.Unlock()
	cp := map[string]float32{}
	var keys []string
	for k, v := range g.attrs {
		cp[k] = v
		keys = append(keys, fmt.Sprintf("%s=%.2f", k, v))
	}
	sort.Strings(keys)
	return cp, strings.Join(keys, " ")
}

func (r *stepRunner) setGamemode(mode string, want int32) bool {
	r.cmd("/gamemode " + mode)
	return r.gfxWait("gamemode "+mode, 4*time.Second, func(g *gfxState) bool { return g.gamemode == want })
}

// --- survival ---

func (r *stepRunner) survivalStage(bx, by, bz int) {
	r.setGamemode("survival", 0)
	r.cmd("/time set day")
	time.Sleep(600 * time.Millisecond)
	attrs, dump := r.attrsDump()
	health, hOK := attrs["minecraft:health"]
	hunger, huOK := attrs["minecraft:player.hunger"]
	if !huOK {
		hunger, huOK = attrs["minecraft:hunger"]
	}
	r.gfxCheck("survival-attrs-health-hunger", hOK && huOK && health > 0 && hunger > 0,
		fmt.Sprintf("health=%.1f hunger=%.1f attrs=[%s]", health, hunger, dump))

	// XP: points + levels must move the synced attributes.
	before, _ := r.attrsDump()
	mark := r.cmdMark()
	r.cmd("/xp add " + r.name + " 100")
	r.cmd("/experience add " + r.name + " 5 levels")
	time.Sleep(900 * time.Millisecond)
	after, dump2 := r.attrsDump()
	xpMoved := false
	for _, k := range []string{"minecraft:player.level", "minecraft:player.experience", "minecraft:experience_level", "minecraft:level"} {
		if after[k] > before[k] {
			xpMoved = true
		}
	}
	outs := r.cmdOutSince(mark, "experience")
	r.gfxCheck("survival-xp-gain", xpMoved && len(outs) > 0,
		fmt.Sprintf("xpAttrsMoved=%v cmd=%v attrs=[%s]", xpMoved, outs, dump2))

	// Effect command (vanilla Bedrock: /effect <player> <effect>
	// [seconds] [amplifier]) must produce a MobEffect packet.
	r.st.mu.Lock()
	effectsBefore := len(r.st.mobEffects)
	r.st.mu.Unlock()
	mark = r.cmdMark()
	r.cmd("/effect @s speed 15 1")
	time.Sleep(900 * time.Millisecond)
	r.st.mu.Lock()
	newEffects := append([]string(nil), r.st.mobEffects[effectsBefore:]...)
	r.st.mu.Unlock()
	effectOut := r.cmdOutSince(mark, "")
	r.gfxCheck("survival-effect-command", len(newEffects) > 0,
		fmt.Sprintf("MobEffect packets=%v cmdOutputs=%v (vanilla: speed effect applied + HUD icon)", newEffects, effectOut))
	r.cmd("/effect @s clear")
	time.Sleep(400 * time.Millisecond)

	// Armor equip: chestplate into armor container slot 1.
	r.cmd("/clear " + r.name)
	r.cmd("/give " + r.name + " iron_chestplate 1")
	r.cmd("/give " + r.name + " shield 1")
	time.Sleep(700 * time.Millisecond)
	armorResp := r.moveInvTo("armor equip chestplate", "minecraft:iron_chestplate", 1, protocol.ContainerArmor, 1)
	offResp := r.moveInvTo("offhand shield", "minecraft:shield", 1, protocol.ContainerOffhand, 0)
	r.gfxCheck("survival-armor-offhand-equip", respOK(armorResp) && respOK(offResp),
		fmt.Sprintf("armorResp=%+v offhandResp=%+v", armorResp, offResp))

	// Spectator must not damage mobs (EXBY 0.7.1 report).
	r.cmd(fmt.Sprintf("/summon sheep %d %d %d", bx+2, by, bz+2))
	time.Sleep(1000 * time.Millisecond)
	sheepBefore := len(r.entitiesOfType("minecraft:sheep"))
	r.setGamemode("spectator", 3)
	r.attack("minecraft:sheep", 4, true)
	time.Sleep(800 * time.Millisecond)
	r.st.mu.Lock()
	sheepDeaths := r.st.deathEvents["minecraft:sheep"] + r.st.removedTypes["minecraft:sheep"]
	r.st.mu.Unlock()
	sheepAfter := len(r.entitiesOfType("minecraft:sheep"))
	r.gfxCheck("survival-spectator-no-damage", sheepBefore > 0 && sheepAfter >= sheepBefore && sheepDeaths == 0,
		fmt.Sprintf("sheep before=%d after=%d deaths=%d (spectator melee must be ignored)", sheepBefore, sheepAfter, sheepDeaths))
	r.setGamemode("survival", 0)
	r.cmd("/kill @e[type=sheep]")
	r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, bx, by, bz))
	r.pos = mgl32.Vec3{float32(bx) + 0.5, float32(by), float32(bz) + 0.5}
	time.Sleep(600 * time.Millisecond)

	// Sleep: bed at night skips to morning (phase2 logic, here
	// with snapshot + SetTime evidence).
	sb := func(x, y, z int, block string) string {
		return fmt.Sprintf("/setblock %d %d %d %s", x, y, z, block)
	}
	r.cmd(sb(bx-2, by-1, bz+1, "stone"))
	r.cmd(sb(bx-2, by-1, bz+2, "stone"))
	r.cmd(sb(bx-2, by, bz+2, "bed"))
	r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, bx-2, by, bz+1))
	r.pos = mgl32.Vec3{float32(bx-2) + 0.5, float32(by), float32(bz+1) + 0.5}
	time.Sleep(500 * time.Millisecond)
	r.cmd("/time set night")
	time.Sleep(500 * time.Millisecond)
	r.useItem(protocol.UseItemActionClickBlock, protocol.BlockPos{int32(bx - 2), int32(by), int32(bz + 2)}, 1)
	slept := r.gfxWait("sleep skips night", 9*time.Second, func(g *gfxState) bool {
		return g.worldTime >= 0 && g.worldTime < 6000
	})
	r.snapshot("12-survival")
	r.st.gfx.mu.Lock()
	worldTime := r.st.gfx.worldTime
	r.st.gfx.mu.Unlock()
	r.gfxCheck("survival-sleep-skips-night", slept,
		fmt.Sprintf("worldTime after bed=%d (night=13000, morning<6000)", worldTime))
	r.cmd("/time set day")
	r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, bx, by, bz))
	r.pos = mgl32.Vec3{float32(bx) + 0.5, float32(by), float32(bz) + 0.5}
	time.Sleep(600 * time.Millisecond)
}

// --- containers ---

type containerCase struct {
	block     string
	wantType  byte
	wantSlots int // 0 = don't assert slot count
	empty     bool
}

func (r *stepRunner) containersStage(bx, by, bz int) {
	r.setGamemode("creative", 1)
	// Row of containers east of spawn, on a stone strip so terrain
	// (canopy/water) cannot eat the placement.
	r.cmd(fmt.Sprintf("/fill %d %d %d %d %d %d stone", bx+3, by-1, bz-3, bx+22, by-1, bz+3))
	r.cmd(fmt.Sprintf("/fill %d %d %d %d %d %d air", bx+3, by, bz-3, bx+22, by+2, bz+3))
	time.Sleep(700 * time.Millisecond)
	cases := []containerCase{
		{"barrel", protocol.ContainerTypeContainer, 27, true},
		{"undyed_shulker_box", protocol.ContainerTypeContainer, 27, true},
		{"hopper", protocol.ContainerTypeHopper, 5, true},
		{"dispenser", protocol.ContainerTypeDispenser, 9, true},
		{"dropper", protocol.ContainerTypeDropper, 9, true},
		{"trapped_chest", protocol.ContainerTypeContainer, 27, true},
		{"brewing_stand", protocol.ContainerTypeBrewingStand, 0, false},
		{"grindstone", protocol.ContainerTypeGrindstone, 0, false},
		{"smithing_table", protocol.ContainerTypeSmithingTable, 0, false},
		{"stonecutter", protocol.ContainerTypeStonecutter, 0, false},
		{"loom", protocol.ContainerTypeLoom, 0, false},
		{"cartography_table", protocol.ContainerTypeCartography, 0, false},
		{"beacon", protocol.ContainerTypeBeacon, 0, false},
		{"crafter", protocol.ContainerTypeCrafter, 9, true},
	}
	for i, c := range cases {
		x := bx + 3 + i
		pos := protocol.BlockPos{int32(x), int32(by), int32(bz)}
		r.cmd(fmt.Sprintf("/setblock %d %d %d %s", x, by, bz, c.block))
		time.Sleep(350 * time.Millisecond)
		// Stand next to it: container auto-close range is ~8.
		r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, x, by, bz+2))
		r.pos = mgl32.Vec3{float32(x) + 0.5, float32(by), float32(bz+2) + 0.5}
		time.Sleep(350 * time.Millisecond)
		open, ok := r.openBlockAt(pos)
		slots, filled, items := r.gridSummary(open.windowID)
		pass := ok && open.typ == c.wantType && open.entityID == -1
		if c.wantSlots > 0 {
			pass = pass && slots == c.wantSlots
		}
		if c.empty {
			pass = pass && filled == 0
		}
		r.gfxCheck("container-"+c.block, pass,
			fmt.Sprintf("open=%v window=%d type=%d want=%d entity=%d slots=%d wantSlots=%d filled=%d items=[%s] (placed container must be empty)",
				ok, open.windowID, open.typ, c.wantType, open.entityID, slots, c.wantSlots, filled, items))
		r.closeLastContainer()
	}

	// Double chest: two adjacent chests = one 54-slot grid.
	dx := bx + 3 + len(cases) + 1
	r.cmd(fmt.Sprintf("/setblock %d %d %d chest", dx, by, bz))
	r.cmd(fmt.Sprintf("/setblock %d %d %d chest", dx+1, by, bz))
	time.Sleep(500 * time.Millisecond)
	r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, dx, by, bz+2))
	r.pos = mgl32.Vec3{float32(dx) + 0.5, float32(by), float32(bz+2) + 0.5}
	time.Sleep(400 * time.Millisecond)
	open, ok := r.openBlockAt(protocol.BlockPos{int32(dx), int32(by), int32(bz)})
	slots, filled, items := r.gridSummary(open.windowID)
	r.gfxCheck("container-double-chest", ok && slots == 54 && filled == 0,
		fmt.Sprintf("open=%v slots=%d want=54 filled=%d items=[%s]", ok, slots, filled, items))
	r.closeLastContainer()

	// Transfer round-trip through a barrel (container id 58).
	r.cmd("/clear " + r.name)
	r.cmd("/give " + r.name + " diamond 3")
	time.Sleep(600 * time.Millisecond)
	barrelPos := protocol.BlockPos{int32(bx + 3), int32(by), int32(bz)}
	r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, bx+3, by, bz+2))
	r.pos = mgl32.Vec3{float32(bx+3) + 0.5, float32(by), float32(bz+2) + 0.5}
	time.Sleep(400 * time.Millisecond)
	open, ok = r.openBlockAt(barrelPos)
	putResp := r.moveInvTo("barrel put diamond", "minecraft:diamond", 2, protocol.ContainerBarrel, 0)
	_, filledAfterPut, itemsAfterPut := r.gridSummary(open.windowID)
	// Take it back: barrel slot 0 -> empty inventory slot.
	dst, _ := r.emptyInvSlot()
	r.st.mu.Lock()
	var barrelStackID int32
	if grid, ok2 := r.st.contByWindow[uint32(open.windowID)]; ok2 && len(grid) > 0 {
		barrelStackID = grid[0].StackNetworkID
	}
	r.st.mu.Unlock()
	takeResp := r.sendRequest("barrel take diamond back",
		moveAction(2, slotInfo(protocol.ContainerBarrel, 0, barrelStackID), slotInfo(cCombined, dst, 0)))
	_, filledAfterTake, _ := r.gridSummary(open.windowID)
	r.gfxCheck("container-barrel-transfer", ok && respOK(putResp) && filledAfterPut >= 1 && respOK(takeResp),
		fmt.Sprintf("put=%+v filledAfterPut=%d items=[%s] take=%+v filledAfterTake=%d invDiamond=%d",
			putResp, filledAfterPut, itemsAfterPut, takeResp, filledAfterTake, r.invTotal("minecraft:diamond")))
	r.closeLastContainer()

	// Ender chest: per-player contents survive close/reopen.
	ex := bx + 3 + len(cases) + 4
	r.cmd(fmt.Sprintf("/setblock %d %d %d ender_chest", ex, by, bz))
	time.Sleep(400 * time.Millisecond)
	r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, ex, by, bz+2))
	r.pos = mgl32.Vec3{float32(ex) + 0.5, float32(by), float32(bz+2) + 0.5}
	time.Sleep(400 * time.Millisecond)
	enderPos := protocol.BlockPos{int32(ex), int32(by), int32(bz)}
	open, ok = r.openBlockAt(enderPos)
	slots, filled, items = r.gridSummary(open.windowID)
	// Ender content rides the dynamic container id.
	_, enderKind, _ := r.containerGrid(open.windowID)
	putResp = r.moveInvTo("ender put diamond", "minecraft:diamond", 1, enderKind, 0)
	r.closeLastContainer()
	time.Sleep(400 * time.Millisecond)
	open2, ok2 := r.openBlockAt(enderPos)
	_, filled2, items2 := r.gridSummary(open2.windowID)
	r.gfxCheck("container-ender-chest-persist", ok && ok2 && slots == 27 && respOK(putResp) && filled2 >= 1,
		fmt.Sprintf("slots=%d filledBefore=%d itemsBefore=[%s] kind=%d put=%+v reopenFilled=%d itemsAfter=[%s]",
			slots, filled, items, enderKind, putResp, filled2, items2))
	r.snapshot("13-containers")
	r.closeLastContainer()

	// Player-placed container in a FRESH chunk must also be
	// empty: structure-loot assignment must not claim it just
	// because the chunk scan saw an empty chest/barrel/dispenser.
	fx, fz := bx+800, bz+800
	r.cmd(fmt.Sprintf("/tp %s %d 121 %d", r.name, fx, fz))
	r.pos = mgl32.Vec3{float32(fx) + 0.5, 121, float32(fz) + 0.5}
	time.Sleep(4000 * time.Millisecond) // fresh chunks load+scan
	r.cmd(fmt.Sprintf("/fill %d 119 %d %d 119 %d stone", fx-2, fz-2, fx+4, fz+2))
	r.cmd(fmt.Sprintf("/setblock %d 120 %d chest", fx+1, fz))
	r.cmd(fmt.Sprintf("/setblock %d 120 %d barrel", fx+2, fz))
	time.Sleep(800 * time.Millisecond)
	for _, tc := range []struct {
		name string
		x    int
	}{{"chest", fx + 1}, {"barrel", fx + 2}} {
		open, ok := r.openBlockAt(protocol.BlockPos{int32(tc.x), 120, int32(fz)})
		_, filled, items := r.gridSummary(open.windowID)
		r.gfxCheck("container-fresh-chunk-placed-empty-"+tc.name, ok && filled == 0,
			fmt.Sprintf("at=%d,120,%d filled=%d items=[%s] (no structure loot in player-placed container)", tc.x, fz, filled, items))
		r.closeLastContainer()
	}
	r.setGamemode("survival", 0)
	r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, bx, by, bz))
	r.pos = mgl32.Vec3{float32(bx) + 0.5, float32(by), float32(bz) + 0.5}
	time.Sleep(600 * time.Millisecond)
	_ = math.Floor
}

// --- furnace / blast / smoker ---

func (r *stepRunner) furnaceStage(bx, by, bz int) {
	r.setGamemode("survival", 0)
	type station struct {
		block, ingredient, want string
		ingContainer            byte
		x                       int
	}
	stations := []station{
		{"furnace", "raw_iron", "minecraft:iron_ingot", protocol.ContainerFurnaceIngredient, bx + 3},
		{"blast_furnace", "raw_gold", "minecraft:gold_ingot", protocol.ContainerBlastFurnaceIngredient, bx + 5},
		{"smoker", "beef", "minecraft:cooked_beef", protocol.ContainerSmokerIngredient, bx + 7},
	}
	r.cmd("/clear " + r.name)
	r.cmd("/give " + r.name + " raw_iron 2")
	r.cmd("/give " + r.name + " raw_gold 2")
	r.cmd("/give " + r.name + " beef 2")
	r.cmd("/give " + r.name + " coal 8")
	time.Sleep(700 * time.Millisecond)
	r.st.mu.Lock()
	setDataBefore := len(r.st.setData)
	r.st.mu.Unlock()
	windows := map[string]byte{}
	for _, s := range stations {
		r.cmd(fmt.Sprintf("/fill %d %d %d %d %d %d stone", s.x-1, by-1, bz-1, s.x+1, by-1, bz+2))
		r.cmd(fmt.Sprintf("/setblock %d %d %d %s", s.x, by, bz, s.block))
		time.Sleep(350 * time.Millisecond)
		r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, s.x, by, bz+2))
		r.pos = mgl32.Vec3{float32(s.x) + 0.5, float32(by), float32(bz+2) + 0.5}
		time.Sleep(350 * time.Millisecond)
		open, ok := r.openBlockAt(protocol.BlockPos{int32(s.x), int32(by), int32(bz)})
		windows[s.block] = open.windowID
		ingResp := r.moveInvTo(s.block+" ingredient", "minecraft:"+s.ingredient, 1, s.ingContainer, 0)
		fuelResp := r.moveInvTo(s.block+" fuel", "minecraft:coal", 2, protocol.ContainerFurnaceFuel, 0)
		r.gfxCheck("furnace-load-"+s.block, ok && respOK(ingResp) && respOK(fuelResp),
			fmt.Sprintf("open=%v window=%d type=%d ingredientResp=%+v fuelResp=%+v", ok, open.windowID, open.typ, ingResp, fuelResp))
		r.closeLastContainer()
	}
	// Vanilla: furnace 10s/item, blast/smoker 5s. Wait 14s total
	// from last load (loads were staggered, so furnace had ~16s).
	fmt.Println("GFX2 furnace: waiting for smelting (14s)")
	time.Sleep(7 * time.Second)
	r.snapshot("14-furnace")
	time.Sleep(7 * time.Second)
	r.st.mu.Lock()
	setData := append([]setDataObs(nil), r.st.setData[setDataBefore:]...)
	r.st.mu.Unlock()
	for _, s := range stations {
		r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, s.x, by, bz+2))
		r.pos = mgl32.Vec3{float32(s.x) + 0.5, float32(by), float32(bz+2) + 0.5}
		time.Sleep(400 * time.Millisecond)
		open, ok := r.openBlockAt(protocol.BlockPos{int32(s.x), int32(by), int32(bz)})
		name, count, present := r.stationSlot(open.windowID, protocol.ContainerFurnaceResult, 0)
		ingName, ingCount, _ := r.stationSlot(open.windowID, s.ingContainer, 0)
		r.gfxCheck("furnace-smelt-"+s.block, ok && present && name == s.want && count >= 1,
			fmt.Sprintf("result=%s x%d want %s; ingredient left=%s x%d; ContainerSetData packets=%d",
				name, count, s.want, ingName, ingCount, len(setData)))
		r.closeLastContainer()
	}
	r.gfxCheck("furnace-progress-bars", len(setData) > 0,
		fmt.Sprintf("ContainerSetData count=%d sample=%v (lit/cook progress for HUD bars)", len(setData), setData[:min(6, len(setData))]))
	r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, bx, by, bz))
	r.pos = mgl32.Vec3{float32(bx) + 0.5, float32(by), float32(bz) + 0.5}
	time.Sleep(500 * time.Millisecond)
}

func min(a, b int) int {
	if a < b {
		return a
	}
	return b
}

// --- enchanting / anvil / grindstone ---

func (r *stepRunner) enchantStage(bx, by, bz int) {
	r.setGamemode("survival", 0)
	r.cmd("/experience add " + r.name + " 30 levels")
	r.cmd("/clear " + r.name)
	r.cmd("/give " + r.name + " diamond_sword 1")
	r.cmd("/give " + r.name + " lapis_lazuli 16")
	time.Sleep(700 * time.Millisecond)
	// Enchanting table + bookshelf ring (level-30 options).
	ex, ez := bx+4, bz-4
	r.cmd(fmt.Sprintf("/fill %d %d %d %d %d %d stone", ex-3, by-1, ez-3, ex+3, by-1, ez+3))
	r.cmd(fmt.Sprintf("/fill %d %d %d %d %d %d air", ex-3, by, ez-3, ex+3, by+2, ez+3))
	r.cmd(fmt.Sprintf("/setblock %d %d %d enchanting_table", ex, by, ez))
	for dx := -2; dx <= 2; dx++ {
		for dz := -2; dz <= 2; dz++ {
			if dx == 0 && dz == 0 {
				continue
			}
			if dx > -2 && dx < 2 && dz > -2 && dz < 2 {
				continue
			}
			r.cmd(fmt.Sprintf("/setblock %d %d %d bookshelf", ex+dx, by, ez+dz))
			r.cmd(fmt.Sprintf("/setblock %d %d %d bookshelf", ex+dx, by+1, ez+dz))
		}
	}
	time.Sleep(600 * time.Millisecond)
	r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, ex, by, ez+1))
	r.pos = mgl32.Vec3{float32(ex) + 0.5, float32(by), float32(ez+1) + 0.5}
	time.Sleep(400 * time.Millisecond)
	r.st.mu.Lock()
	optsBefore := len(r.st.enchantOpts)
	r.st.mu.Unlock()
	open, ok := r.openBlockAt(protocol.BlockPos{int32(ex), int32(by), int32(ez)})
	swordResp := r.moveInvTo("enchant input sword", "minecraft:diamond_sword", 1, protocol.ContainerEnchantingInput, 0)
	lapisResp := r.moveInvTo("enchant lapis", "minecraft:lapis_lazuli", 3, protocol.ContainerEnchantingMaterial, 0)
	time.Sleep(1200 * time.Millisecond)
	r.st.mu.Lock()
	opts := append([]enchantObs(nil), r.st.enchantOpts[optsBefore:]...)
	r.st.mu.Unlock()
	bestOpts := 0
	detail := ""
	for _, o := range opts {
		if o.options > bestOpts {
			bestOpts, detail = o.options, o.detail
		}
	}
	r.gfxCheck("enchant-table-options", ok && respOK(swordResp) && respOK(lapisResp) && bestOpts >= 1,
		fmt.Sprintf("open=%v type=%d swordResp=%+v lapisResp=%+v PlayerEnchantOptions packets=%d bestOptions=%d [%s]",
			ok, open.typ, swordResp, lapisResp, len(opts), bestOpts, detail))
	r.snapshot("15-enchant")
	// Take sword+lapis back out.
	// Fixed destination slots: the server intermittently syncs an
	// empty InventoryContent, so emptyInvSlot races and can pick
	// the slot the previous take-back just filled.
	dst := byte(9)
	r.sendRequest("enchant take sword back", moveAction(1, slotInfo(protocol.ContainerEnchantingInput, 0, 0), slotInfo(cCombined, dst, 0)))
	// Wait for inventory sync before picking the next free slot,
	// or lapis lands on the sword's slot and eats it.
	swordBack := r.waitFor("sword back in inventory", 4*time.Second, func(st *state) bool {
		for key, content := range st.invContents {
			if key>>8 != 0 || len(content) != 36 {
				continue
			}
			for _, it := range content {
				if st.itemNames[it.Stack.NetworkID] == "minecraft:diamond_sword" {
					return true
				}
			}
		}
		return false
	})
	r.gfxCheck("enchant-takeback-preserves-item", swordBack,
		fmt.Sprintf("swordBackInInventory=%v invSword=%d", swordBack, r.invTotal("minecraft:diamond_sword")))
	r.sendRequest("enchant take lapis back", moveAction(3, slotInfo(protocol.ContainerEnchantingMaterial, 0, 0), slotInfo(cCombined, 10, 0)))
	// Sword to hotbar slot 0 so /enchant sees it held.
	r.sendRequest("sword to hotbar", moveAction(1, slotInfo(cCombined, 9, 0), slotInfo(cCombined, 0, 0)))
	time.Sleep(600 * time.Millisecond)
	r.closeLastContainer()

	// /enchant on held sword must write enchant NBT the client sees.
	swordSlot, _, _, haveSword := r.invSlot("minecraft:diamond_sword", 1)
	if haveSword && swordSlot < 9 {
		var held protocol.ItemInstance
		r.st.mu.Lock()
		for key, content := range r.st.invContents {
			if key>>8 == 0 && len(content) == 36 && int(swordSlot) < len(content) {
				held = content[swordSlot]
			}
		}
		r.st.mu.Unlock()
		_ = r.conn.WritePacket(&packet.MobEquipment{
			EntityRuntimeID: r.selfID,
			NewItem:         held,
			InventorySlot:   swordSlot,
			HotBarSlot:      swordSlot,
			WindowID:        0,
		})
		time.Sleep(400 * time.Millisecond)
	}
	mark := r.cmdMark()
	r.cmd("/enchant @s sharpness 3")
	time.Sleep(900 * time.Millisecond)
	enchNBT := ""
	r.st.mu.Lock()
	for key, content := range r.st.invContents {
		if key>>8 != 0 || len(content) != 36 {
			continue
		}
		for _, it := range content {
			if r.st.itemNames[it.Stack.NetworkID] == "minecraft:diamond_sword" && len(it.Stack.NBTData) > 0 {
				enchNBT = fmt.Sprintf("%v", it.Stack.NBTData)
			}
		}
	}
	r.st.mu.Unlock()
	r.gfxCheck("enchant-command-nbt", enchNBT != "" && strings.Contains(enchNBT, "ench"),
		fmt.Sprintf("swordSlot=%d cmd=%v swordNBT=%s", swordSlot, r.cmdOutSince(mark, ""), enchNBT))

	// Anvil: insert enchanted sword, result preview must appear.
	ax := bx + 4
	r.cmd(fmt.Sprintf("/setblock %d %d %d anvil", ax, by, bz-1))
	time.Sleep(400 * time.Millisecond)
	r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, ax, by, bz+1))
	r.pos = mgl32.Vec3{float32(ax) + 0.5, float32(by), float32(bz+1) + 0.5}
	time.Sleep(400 * time.Millisecond)
	open, ok = r.openBlockAt(protocol.BlockPos{int32(ax), int32(by), int32(bz - 1)})
	anvilResp := r.moveInvTo("anvil input sword", "minecraft:diamond_sword", 1, protocol.ContainerAnvilInput, 0)
	time.Sleep(900 * time.Millisecond)
	previewName, _, previewPresent := r.stationSlot(open.windowID, protocol.ContainerAnvilResultPreview, 0)
	r.gfxCheck("anvil-preview", ok && respOK(anvilResp) && previewPresent,
		fmt.Sprintf("open=%v resp=%+v preview=%s present=%v", ok, anvilResp, previewName, previewPresent))
	r.sendRequest("anvil take sword back", moveAction(1, slotInfo(protocol.ContainerAnvilInput, 0, 0), slotInfo(cCombined, 0, 0)))
	r.closeLastContainer()

	// Grindstone: enchanted sword in, disenchant preview out.
	gx := bx + 6
	r.cmd(fmt.Sprintf("/setblock %d %d %d grindstone", gx, by, bz-1))
	time.Sleep(400 * time.Millisecond)
	r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, gx, by, bz+1))
	r.pos = mgl32.Vec3{float32(gx) + 0.5, float32(by), float32(bz+1) + 0.5}
	time.Sleep(400 * time.Millisecond)
	open, ok = r.openBlockAt(protocol.BlockPos{int32(gx), int32(by), int32(bz - 1)})
	grindResp := r.moveInvTo("grindstone input sword", "minecraft:diamond_sword", 1, protocol.ContainerGrindstoneInput, 0)
	time.Sleep(900 * time.Millisecond)
	previewName, _, previewPresent = r.stationSlot(open.windowID, protocol.ContainerGrindstoneResultPreview, 0)
	r.gfxCheck("grindstone-preview", ok && respOK(grindResp) && previewPresent,
		fmt.Sprintf("open=%v resp=%+v preview=%s present=%v", ok, grindResp, previewName, previewPresent))
	r.sendRequest("grindstone take sword back", moveAction(1, slotInfo(protocol.ContainerGrindstoneInput, 0, 0), slotInfo(cCombined, 0, 0)))
	r.closeLastContainer()
	r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, bx, by, bz))
	r.pos = mgl32.Vec3{float32(bx) + 0.5, float32(by), float32(bz) + 0.5}
	time.Sleep(500 * time.Millisecond)
}

// --- mob species ---

func (r *stepRunner) speciesStage(bx, by, bz int) {
	r.setGamemode("creative", 1) // observe without being killed
	r.cmd("/time set day")
	// Walled pen with roof (hostiles must not burn) east of spawn.
	px, pz := bx+14, bz+8
	r.cmd(fmt.Sprintf("/fill %d %d %d %d %d %d stone", px-8, by-1, pz-8, px+8, by-1, pz+8))
	r.cmd(fmt.Sprintf("/fill %d %d %d %d %d %d air", px-8, by, pz-8, px+8, by+4, pz+8))
	r.cmd(fmt.Sprintf("/fill %d %d %d %d %d %d stone", px-8, by+5, pz-8, px+8, by+5, pz+8))
	for _, wall := range []string{
		fmt.Sprintf("/fill %d %d %d %d %d %d cobblestone", px-8, by, pz-8, px+8, by+2, pz-8),
		fmt.Sprintf("/fill %d %d %d %d %d %d cobblestone", px-8, by, pz+8, px+8, by+2, pz+8),
		fmt.Sprintf("/fill %d %d %d %d %d %d cobblestone", px-8, by, pz-8, px-8, by+2, pz+8),
		fmt.Sprintf("/fill %d %d %d %d %d %d cobblestone", px+8, by, pz-8, px+8, by+2, pz+8),
	} {
		r.cmd(wall)
	}
	time.Sleep(800 * time.Millisecond)
	r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, px, by+3, pz))
	r.pos = mgl32.Vec3{float32(px) + 0.5, float32(by + 3), float32(pz) + 0.5}
	time.Sleep(500 * time.Millisecond)

	species := []string{"cow", "sheep", "chicken", "wolf", "fox", "bee",
		"zombie", "spider", "enderman", "witch", "pillager", "slime",
		"iron_golem", "villager", "axolotl", "goat"}
	type seenInfo struct {
		pos   mgl32.Vec3
		moves int
		meta  int
	}
	before := map[string]int{}
	r.st.mu.Lock()
	for _, sp := range species {
		before[sp] = r.st.actorSeen["minecraft:"+sp]
	}
	r.st.mu.Unlock()
	for i, sp := range species {
		x := px - 6 + (i%4)*4
		z := pz - 6 + (i/4)*4
		r.cmd(fmt.Sprintf("/summon %s %d %d %d", sp, x, by, z))
	}
	time.Sleep(3500 * time.Millisecond)
	r.snapshot("16-species")
	first := map[string]seenInfo{}
	for _, sp := range species {
		ents := r.entitiesOfType("minecraft:" + sp)
		if len(ents) > 0 {
			e := ents[len(ents)-1]
			first[sp] = seenInfo{e.pos, e.moves, len(e.metadata)}
		}
	}
	time.Sleep(4000 * time.Millisecond)
	movedCount := 0
	for _, sp := range species {
		ents := r.entitiesOfType("minecraft:" + sp)
		r.st.mu.Lock()
		seen := r.st.actorSeen["minecraft:"+sp] > before[sp]
		r.st.mu.Unlock()
		moved := false
		meta := 0
		if seen && len(ents) > 0 {
			e := ents[len(ents)-1]
			meta = len(e.metadata)
			if f, ok := first[sp]; ok {
				moved = e.moves > f.moves || e.pos.Sub(f.pos).Len() > 0.5
			}
		}
		if moved {
			movedCount++
		}
		r.gfxCheck("species-"+sp, seen,
			fmt.Sprintf("AddActor seen=%v count=%d movedIn4s=%v metadataKeys=%d", seen, len(ents), moved, meta))
	}
	r.gfxCheck("species-movement", movedCount >= len(species)/2,
		fmt.Sprintf("%d/%d species moved within 4s in pen (idle/wander AI)", movedCount, len(species)))

	// Cleanup pen first (wolf/golem kill pen-mates), then fresh
	// death + loot per family (survival melee).
	for _, sp := range species {
		r.cmd("/kill @e[type=" + sp + "]")
	}
	time.Sleep(800 * time.Millisecond)
	r.setGamemode("survival", 0)
	for _, sp := range []string{"cow", "chicken", "pig"} { // guaranteed drops; zombie flesh is 0-2 RNG
		r.cmd(fmt.Sprintf("/summon %s %d %d %d", sp, px, by, pz))
		time.Sleep(900 * time.Millisecond)
		r.st.mu.Lock()
		itemsBefore := r.st.addItems
		deathsBefore := r.st.deathEvents["minecraft:"+sp] + r.st.removedTypes["minecraft:"+sp]
		r.st.mu.Unlock()
		r.attack("minecraft:"+sp, 20, true)
		time.Sleep(1200 * time.Millisecond)
		r.st.mu.Lock()
		dead := r.st.deathEvents["minecraft:"+sp]+r.st.removedTypes["minecraft:"+sp] > deathsBefore
		loot := r.st.addItems > itemsBefore
		r.st.mu.Unlock()
		r.gfxCheck("species-death-loot-"+sp, dead && loot,
			fmt.Sprintf("dead=%v lootDrop=%v", dead, loot))
	}
	for _, sp := range species {
		r.cmd("/kill @e[type=" + sp + "]")
	}
	r.cmd("/time set day")
	r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, bx, by, bz))
	r.pos = mgl32.Vec3{float32(bx) + 0.5, float32(by), float32(bz) + 0.5}
	time.Sleep(600 * time.Millisecond)
}

// --- redstone ---

func (r *stepRunner) redstoneStage(bx, by, bz int) {
	r.setGamemode("survival", 0)
	// Bench platform south of spawn at by (feet level), stone floor.
	rx, rz := bx-4, bz+10
	r.cmd(fmt.Sprintf("/fill %d %d %d %d %d %d stone", rx-2, by-1, rz-2, rx+20, by-1, rz+6))
	r.cmd(fmt.Sprintf("/fill %d %d %d %d %d %d air", rx-2, by, rz-2, rx+20, by+3, rz+6))
	time.Sleep(700 * time.Millisecond)
	r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, rx, by, rz+4))
	r.pos = mgl32.Vec3{float32(rx) + 0.5, float32(by), float32(rz+4) + 0.5}
	time.Sleep(400 * time.Millisecond)
	sb := func(x, y, z int, block string) {
		r.cmd(fmt.Sprintf("/setblock %d %d %d %s", x, y, z, block))
	}
	click := func(x, y, z int) {
		r.useItem(protocol.UseItemActionClickBlock, protocol.BlockPos{int32(x), int32(y), int32(z)}, 1)
	}
	lampLit := func(x, y, z int) bool {
		name, _, _ := r.blockAt(x, y, z)
		return strings.Contains(name, "lit_redstone_lamp")
	}

	// 1. Lever -> wire -> lamp on, then off again.
	sb(rx, by, rz, "lever")
	sb(rx+1, by, rz, "redstone_wire")
	sb(rx+2, by, rz, "redstone_wire")
	sb(rx+3, by, rz, "redstone_lamp")
	time.Sleep(800 * time.Millisecond)
	offName, offStates, _ := r.blockAt(rx+3, by, rz)
	click(rx, by, rz)
	lampOn := r.waitBlock("lamp on", rx+3, by, rz, 3*time.Second, func(name, states string) bool {
		return lampLit(rx+3, by, rz)
	})
	onName, onStates, _ := r.blockAt(rx+3, by, rz)
	wireName, wireStates, _ := r.blockAt(rx+1, by, rz)
	click(rx, by, rz)
	lampOff := r.waitBlock("lamp off", rx+3, by, rz, 3*time.Second, func(name, states string) bool {
		return name == "minecraft:redstone_lamp"
	})
	r.gfxCheck("redstone-lever-wire-lamp", lampOn && lampOff,
		fmt.Sprintf("lamp off=%s[%s] on=%s[%s] backOff=%v wire=%s[%s]", offName, offStates, onName, onStates, lampOff, wireName, wireStates))

	// 2. Repeater: lever -> repeater -> wire -> lamp.
	sb(rx, by, rz+2, "lever")
	sb(rx+1, by, rz+2, `unpowered_repeater ["minecraft:cardinal_direction"="east"]`)
	sb(rx+2, by, rz+2, "redstone_wire")
	sb(rx+3, by, rz+2, "redstone_lamp")
	time.Sleep(800 * time.Millisecond)
	_, repOffStates, _ := r.blockAt(rx+3, by, rz+2)
	click(rx, by, rz+2)
	repOn := r.waitBlock("repeater lamp on", rx+3, by, rz+2, 4*time.Second, func(name, states string) bool {
		return lampLit(rx+3, by, rz+2)
	})
	_ = repOffStates
	repName, repStates, _ := r.blockAt(rx+1, by, rz+2)
	r.gfxCheck("redstone-repeater", repOn,
		fmt.Sprintf("lampAfterRepeater=%v repeater=%s[%s] (facing/delay states as decoded)", repOn, repName, repStates))
	click(rx, by, rz+2)
	time.Sleep(600 * time.Millisecond)

	// 3. Piston pushes a stone block when powered.
	px := rx + 6
	sb(px, by, rz, `piston ["minecraft:facing_direction"="east"]`)
	sb(px+1, by, rz, "stone")
	sb(px, by+1, rz, "lever")
	time.Sleep(800 * time.Millisecond)
	click(px, by+1, rz)
	pushed := r.waitBlock("piston push", px+2, by, rz, 3*time.Second, func(name, states string) bool {
		return strings.Contains(name, "stone") || strings.Contains(name, "piston")
	})
	pistonName, pistonStates, _ := r.blockAt(px, by, rz)
	headName, headStates, _ := r.blockAt(px+1, by, rz)
	targetName, _, _ := r.blockAt(px+2, by, rz)
	r.gfxCheck("redstone-piston-push", pushed && strings.Contains(targetName, "stone"),
		fmt.Sprintf("piston=%s[%s] head=%s[%s] pushedTo=%s (vanilla: stone moves +1, head extends)", pistonName, pistonStates, headName, headStates, targetName))
	click(px, by+1, rz)
	time.Sleep(600 * time.Millisecond)

	// 4. Comparator reads a filled chest -> wire -> lamp.
	cx := rx + 10
	sb(cx, by, rz, "chest")
	sb(cx+1, by, rz, `unpowered_comparator ["minecraft:cardinal_direction"="east"]`)
	sb(cx+2, by, rz, "redstone_wire")
	sb(cx+3, by, rz, "redstone_lamp")
	time.Sleep(600 * time.Millisecond)
	r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, cx, by, rz+2))
	r.pos = mgl32.Vec3{float32(cx) + 0.5, float32(by), float32(rz+2) + 0.5}
	time.Sleep(400 * time.Millisecond)
	r.cmd("/clear " + r.name)
	r.cmd("/give " + r.name + " cobblestone 64")
	time.Sleep(600 * time.Millisecond)
	open, ok := r.openBlockAt(protocol.BlockPos{int32(cx), int32(by), int32(rz)})
	_, chestKind, _ := r.containerGrid(open.windowID)
	putResp := r.moveInvTo("comparator chest fill", "minecraft:cobblestone", 64, chestKind, 0)
	r.closeLastContainer()
	compLamp := r.waitBlock("comparator lamp", cx+3, by, rz, 4*time.Second, func(name, states string) bool {
		return lampLit(cx+3, by, rz)
	})
	compName, compStates, _ := r.blockAt(cx+1, by, rz)
	_, lampStates, _ := r.blockAt(cx+3, by, rz)
	r.gfxCheck("redstone-comparator-container", ok && respOK(putResp) && compLamp,
		fmt.Sprintf("chestOpen=%v put=%+v comparator=%s[%s] lampStates=[%s] lit=%v", ok, putResp, compName, compStates, lampStates, compLamp))

	// 5. Dispenser fires an arrow on lever power.
	dx := rx + 15
	sb(dx, by, rz, "dispenser")
	sb(dx, by+1, rz, "lever")
	time.Sleep(600 * time.Millisecond)
	r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, dx, by, rz+2))
	r.pos = mgl32.Vec3{float32(dx) + 0.5, float32(by), float32(rz+2) + 0.5}
	time.Sleep(400 * time.Millisecond)
	r.cmd("/give " + r.name + " arrow 4")
	time.Sleep(500 * time.Millisecond)
	open, ok = r.openBlockAt(protocol.BlockPos{int32(dx), int32(by), int32(rz)})
	_, dispKind, _ := r.containerGrid(open.windowID)
	putResp = r.moveInvTo("dispenser load arrow", "minecraft:arrow", 4, dispKind, 0)
	r.closeLastContainer()
	r.st.gfx.mu.Lock()
	arrowsBefore := r.st.gfx.arrowSeen
	r.st.gfx.mu.Unlock()
	click(dx, by+1, rz)
	fired := r.gfxWait("dispenser arrow", 4*time.Second, func(g *gfxState) bool {
		return g.arrowSeen > arrowsBefore
	})
	r.gfxCheck("redstone-dispenser-fire", ok && respOK(putResp) && fired,
		fmt.Sprintf("open=%v load=%+v arrowEntitySeen=%v", ok, putResp, fired))

	// 6. Hopper: top chest -> hopper -> bottom chest transfer.
	hx, hz := rx+15, rz+3
	sb(hx, by+2, hz, "chest")
	sb(hx, by+1, hz, "hopper")
	sb(hx, by, hz, "chest")
	time.Sleep(600 * time.Millisecond)
	r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, hx, by+2, hz+2))
	r.pos = mgl32.Vec3{float32(hx) + 0.5, float32(by + 2), float32(hz+2) + 0.5}
	time.Sleep(400 * time.Millisecond)
	r.cmd("/give " + r.name + " diamond 2")
	time.Sleep(500 * time.Millisecond)
	open, ok = r.openBlockAt(protocol.BlockPos{int32(hx), int32(by + 2), int32(hz)})
	_, topKind, _ := r.containerGrid(open.windowID)
	putResp = r.moveInvTo("hopper top chest diamond", "minecraft:diamond", 2, topKind, 0)
	r.closeLastContainer()
	time.Sleep(3500 * time.Millisecond) // hopper: 8 ticks/item vanilla
	r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, hx, by, hz+2))
	r.pos = mgl32.Vec3{float32(hx) + 0.5, float32(by), float32(hz+2) + 0.5}
	time.Sleep(400 * time.Millisecond)
	open, ok2 := r.openBlockAt(protocol.BlockPos{int32(hx), int32(by), int32(hz)})
	_, bottomFilled, bottomItems := r.gridSummary(open.windowID)
	r.gfxCheck("redstone-hopper-transfer", ok && ok2 && respOK(putResp) && bottomFilled >= 1,
		fmt.Sprintf("put=%+v bottomChestFilled=%d items=[%s] after 3.5s", putResp, bottomFilled, bottomItems))
	r.snapshot("17-redstone")
	r.closeLastContainer()
	r.setGamemode("survival", 0)
	r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, bx, by, bz))
	r.pos = mgl32.Vec3{float32(bx) + 0.5, float32(by), float32(bz) + 0.5}
	time.Sleep(600 * time.Millisecond)
}

// --- structures locate ---

type locateResult struct {
	name          string
	x, y, z, dist int
	found         bool
	raw           string
}

func (r *stepRunner) structuresStage(bx, by, bz int) {
	overworld := []string{"village", "desert_temple", "jungle_temple", "pillager_outpost",
		"woodland_mansion", "ocean_monument", "ocean_ruin", "shipwreck", "igloo",
		"witch_hut", "ruined_portal", "mineshaft", "stronghold", "ancient_city",
		"trail_ruins", "fossil", "buried_treasure", "trial_chambers"}
	dimGated := []string{"nether_fortress", "bastion_remnant", "end_city"}
	var results []locateResult
	for _, name := range append(append([]string(nil), overworld...), dimGated...) {
		mark := r.cmdMark()
		r.cmd("/locate structure " + name)
		// Locate scans can take seconds; poll for any output.
		var raw string
		deadline := time.Now().Add(12 * time.Second)
		for time.Now().Before(deadline) {
			outs := r.cmdOutSince(mark, "")
			// cmdOutSince with "" matches all; filter locate-ish.
			for _, o := range outs {
				if strings.Contains(o, "nearest") || strings.Contains(o, "structure") ||
					strings.Contains(o, "generates") || strings.Contains(o, "Unknown") {
					raw = o
					break
				}
			}
			if raw != "" {
				break
			}
			time.Sleep(150 * time.Millisecond)
		}
		res := locateResult{name: name, raw: raw}
		if m := locateRe.FindStringSubmatch(raw); m != nil {
			fmt.Sscanf(m[2], "%d", &res.x)
			fmt.Sscanf(m[3], "%d", &res.y)
			fmt.Sscanf(m[4], "%d", &res.z)
			fmt.Sscanf(m[5], "%d", &res.dist)
			res.found = true
		}
		results = append(results, res)
		fmt.Printf("GFX2 locate %s found=%v dist=%d raw=%q\n", name, res.found, res.dist, raw)
	}
	foundCount := 0
	for _, res := range results {
		isDimGated := false
		for _, d := range dimGated {
			if res.name == d {
				isDimGated = true
			}
		}
		if isDimGated {
			// From overworld, vanilla-gated structures must say
			// they generate elsewhere, not "unknown".
			ok := strings.Contains(res.raw, "generates in") || res.found
			r.gfxCheck("locate-"+res.name, ok,
				fmt.Sprintf("raw=%q (dimension-gated from overworld)", res.raw))
			continue
		}
		if res.found {
			foundCount++
		}
		r.gfxCheck("locate-"+res.name, res.found,
			fmt.Sprintf("at=[%d %d %d] dist=%d raw=%q", res.x, res.y, res.z, res.dist, res.raw))
	}
	r.gfxCheck("locate-overworld-coverage", foundCount == len(overworld),
		fmt.Sprintf("%d/%d overworld structures locatable", foundCount, len(overworld)))

	// Teleport to the 3 nearest found structures, snapshot each,
	// and verify decoded chunks + structure-ish blocks/entities.
	var found []locateResult
	for _, res := range results {
		if res.found && res.name != "village" { // village has its own stage
			found = append(found, res)
		}
	}
	sort.Slice(found, func(i, j int) bool { return found[i].dist < found[j].dist })
	if len(found) > 3 {
		found = found[:3]
	}
	r.setGamemode("creative", 1)
	for _, res := range found {
		r.st.mu.Lock()
		chunksBefore := r.st.levelChunks
		r.st.mu.Unlock()
		r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, res.x, res.y+8, res.z))
		r.pos = mgl32.Vec3{float32(res.x) + 0.5, float32(res.y + 8), float32(res.z) + 0.5}
		time.Sleep(6000 * time.Millisecond)
		r.syncPosFromGfx()
		r.snapshot("18-structure-" + res.name)
		r.st.mu.Lock()
		newChunks := r.st.levelChunks - chunksBefore
		r.st.mu.Unlock()
		blocks := r.countBlocksNear(r.pos, 40, []string{
			"planks", "cobblestone", "stone_bricks", "sandstone", "prismarine",
			"chest", "door", "torch", "bed", "spawner", "rail", "sculk",
			"terracotta", "log", "fence", "glass", "wool", "hay", "bone"})
		ents := 0
		g := r.st.gfx
		g.mu.Lock()
		for _, e := range g.entities {
			if !e.dead && math.Abs(float64(e.pos[0]-r.pos[0])) < 64 && math.Abs(float64(e.pos[2]-r.pos[2])) < 64 {
				ents++
			}
		}
		g.mu.Unlock()
		r.gfxCheck("structure-visit-"+res.name, newChunks >= 4 && blocks >= 10,
			fmt.Sprintf("dist=%d newChunks=%d structureishBlocks40=%d entities64=%d pos=%.0f,%.0f,%.0f (see 18-structure-%s-top.png)",
				res.dist, newChunks, blocks, ents, r.pos[0], r.pos[1], r.pos[2], res.name))
	}
	// Chunk streaming: return to spawn, chunks must flow again.
	r.st.mu.Lock()
	chunksBefore := r.st.levelChunks
	r.st.mu.Unlock()
	r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, bx, by, bz))
	r.pos = mgl32.Vec3{float32(bx) + 0.5, float32(by), float32(bz) + 0.5}
	time.Sleep(5000 * time.Millisecond)
	r.st.mu.Lock()
	returnChunks := r.st.levelChunks - chunksBefore
	r.st.mu.Unlock()
	r.gfxCheck("chunk-stream-return", returnChunks >= 4,
		fmt.Sprintf("LevelChunks on return to spawn=%d", returnChunks))
	r.setGamemode("survival", 0)
	time.Sleep(500 * time.Millisecond)
}

// --- nether portal build + travel ---

func (r *stepRunner) portalStage(bx, by, bz int) {
	r.setGamemode("creative", 1)
	px, pz := bx-8, bz-6
	r.cmd(fmt.Sprintf("/fill %d %d %d %d %d %d stone", px-2, by-1, pz-2, px+6, by-1, pz+3))
	r.cmd(fmt.Sprintf("/fill %d %d %d %d %d %d air", px-2, by, pz-2, px+6, by+6, pz+3))
	time.Sleep(600 * time.Millisecond)
	// 4x5 obsidian frame in the x/y plane at pz.
	for dx := 0; dx < 4; dx++ {
		r.cmd(fmt.Sprintf("/setblock %d %d %d obsidian", px+dx, by, pz))
		r.cmd(fmt.Sprintf("/setblock %d %d %d obsidian", px+dx, by+4, pz))
	}
	for dy := 1; dy < 4; dy++ {
		r.cmd(fmt.Sprintf("/setblock %d %d %d obsidian", px, by+dy, pz))
		r.cmd(fmt.Sprintf("/setblock %d %d %d obsidian", px+3, by+dy, pz))
	}
	time.Sleep(700 * time.Millisecond)
	// Light it: fire in the frame (flint&steel equivalent state).
	r.cmd(fmt.Sprintf("/setblock %d %d %d fire", px+1, by+1, pz))
	portalLit := r.waitBlock("portal blocks", px+1, by+2, pz, 5*time.Second, func(name, states string) bool {
		return strings.Contains(name, "portal")
	})
	innerName, innerStates, _ := r.blockAt(px+1, by+1, pz)
	upperName, _, _ := r.blockAt(px+1, by+2, pz)
	r.snapshot("19-portal")
	r.gfxCheck("portal-frame-lights", portalLit,
		fmt.Sprintf("inner=%s[%s] upper=%s (vanilla: fire in obsidian frame fills portal blocks)", innerName, innerStates, upperName))
	if portalLit {
		r.st.gfx.mu.Lock()
		dimBefore := r.st.gfx.dimension
		r.st.gfx.mu.Unlock()
		r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, px+1, by+1, pz))
		r.pos = mgl32.Vec3{float32(px+1) + 0.5, float32(by + 1), float32(pz) + 0.5}
		travelled := r.gfxWait("portal travel to nether", 15*time.Second, func(g *gfxState) bool {
			return g.dimension == 1
		})
		r.st.gfx.mu.Lock()
		dimAfter := r.st.gfx.dimension
		changes := append([]int32(nil), r.st.gfx.dimChanges...)
		r.st.gfx.mu.Unlock()
		r.gfxCheck("portal-travel-nether", travelled && dimBefore == 0,
			fmt.Sprintf("dim %d->%d sequence=%v", dimBefore, dimAfter, changes))
		if travelled {
			time.Sleep(3000 * time.Millisecond)
			r.snapshot("19-portal-nether")
			r.cmd("/dimension overworld")
			back := r.gfxWait("portal stage return overworld", 30*time.Second, func(g *gfxState) bool {
				return g.dimension == 0
			})
			r.gfxCheck("portal-return-overworld", back, "ChangeDimension back to 0")
			r.syncPosFromGfx()
		}
	}
	r.setGamemode("survival", 0)
	r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, bx, by, bz))
	r.pos = mgl32.Vec3{float32(bx) + 0.5, float32(by), float32(bz) + 0.5}
	time.Sleep(800 * time.Millisecond)
}

// --- multiplayer: second real client ---

type secondClient struct {
	conn      *minecraft.Conn
	mu        sync.Mutex
	chats     []string
	invItems  map[string]int
	readErrs  int
	addPlayer []string
	done      chan struct{}
}

func dialSecond(addr, name, uuid string) (*secondClient, error) {
	cd, _ := makeSkinClientData("custom")
	d := minecraft.Dialer{
		IdentityData: login.IdentityData{DisplayName: name, Identity: uuid},
		ClientData:   cd,
	}
	conn, err := d.DialTimeout("raknet", addr, 20*time.Second)
	if err != nil {
		return nil, err
	}
	if err := conn.DoSpawnTimeout(30 * time.Second); err != nil {
		_ = conn.Close()
		return nil, err
	}
	sc := &secondClient{conn: conn, invItems: map[string]int{}, done: make(chan struct{})}
	itemNames := map[int32]string{}
	for _, e := range conn.GameData().Items {
		itemNames[int32(e.RuntimeID)] = e.Name
	}
	go func() {
		defer close(sc.done)
		for {
			_ = conn.SetReadDeadline(time.Now().Add(2 * time.Second))
			pk, err := conn.ReadPacket()
			if err != nil {
				if strings.Contains(err.Error(), "deadline") {
					continue
				}
				sc.mu.Lock()
				sc.readErrs++
				sc.mu.Unlock()
				return
			}
			sc.mu.Lock()
			switch p := pk.(type) {
			case *packet.Text:
				sc.chats = append(sc.chats, p.Message)
			case *packet.AddPlayer:
				sc.addPlayer = append(sc.addPlayer, p.Username)
			case *packet.InventoryContent:
				if p.WindowID == 0 && len(p.Content) == 36 {
					sc.invItems = map[string]int{}
					for _, it := range p.Content {
						if it.Stack.NetworkID != 0 {
							sc.invItems[itemNames[it.Stack.NetworkID]] += int(it.Stack.Count)
						}
					}
				}
			}
			sc.mu.Unlock()
		}
	}()
	return sc, nil
}

func (sc *secondClient) cmd(line string) {
	_ = sc.conn.WritePacket(&packet.CommandRequest{
		CommandLine: line,
		CommandOrigin: protocol.CommandOrigin{
			Origin: protocol.CommandOriginPlayer, UUID: [16]byte{9, 9, 9}, RequestID: "second",
		},
	})
	time.Sleep(450 * time.Millisecond)
}

func (sc *secondClient) close() {
	_ = sc.conn.Close()
	select {
	case <-sc.done:
	case <-time.After(3 * time.Second):
	}
}

var _ = slog.New

func (r *stepRunner) multiplayerStage(bx, by, bz int) {
	if r.addr == "" {
		r.gfxCheck("multiplayer-second-client", false, "no server addr recorded in runner")
		return
	}
	r.setGamemode("survival", 0)
	r.cmd(fmt.Sprintf("/tp %s %d %d %d", r.name, bx, by, bz))
	r.pos = mgl32.Vec3{float32(bx) + 0.5, float32(by), float32(bz) + 0.5}
	time.Sleep(600 * time.Millisecond)
	r.st.mu.Lock()
	playersBefore := len(r.st.addPlayers)
	chatsBefore := len(r.st.chats)
	r.st.mu.Unlock()

	sc, err := dialSecond(r.addr, "SecondTest", "22222222-3333-4444-5555-666666666666")
	if err != nil {
		r.gfxCheck("multiplayer-second-client", false, fmt.Sprintf("dial/spawn error: %v", err))
		return
	}
	// Second player teleports next to us and chats.
	sc.cmd(fmt.Sprintf("/tp SecondTest %d %d %d", bx+2, by, bz))
	_ = sc.conn.WritePacket(&packet.Text{
		TextType: packet.TextTypeChat, SourceName: "SecondTest",
		Message: "hello from second client",
	})
	time.Sleep(2500 * time.Millisecond)
	r.st.mu.Lock()
	newPlayers := append([]string(nil), r.st.addPlayers[playersBefore:]...)
	chatSeen := false
	for _, c := range r.st.chats[chatsBefore:] {
		if strings.Contains(c, "hello from second client") {
			chatSeen = true
		}
	}
	skinSeen := false
	for _, o := range r.st.skinObs {
		if o.username == "SecondTest" && len(o.skin.SkinData) == 64*64*4 {
			skinSeen = true
		}
	}
	listSeen := false
	for _, n := range r.st.playerListNames {
		if n == "SecondTest" {
			listSeen = true
		}
	}
	r.st.mu.Unlock()
	secondEnts := r.entitiesOfType("minecraft:player:SecondTest")
	r.snapshot("20-multiplayer")
	r.gfxCheck("multiplayer-addplayer", len(newPlayers) > 0 && len(secondEnts) > 0,
		fmt.Sprintf("AddPlayer=%v entityInModel=%d playerList=%v", newPlayers, len(secondEnts), listSeen))
	r.gfxCheck("multiplayer-skin-relay", skinSeen,
		"SecondTest skin (64x64) relayed to first client via PlayerList")
	r.gfxCheck("multiplayer-chat", chatSeen, "second client chat broadcast to first")

	// Movement: second teleports 6 blocks; first must see it move
	// (MovePlayer for other entity and/or model position change).
	var posBefore mgl32.Vec3
	if len(secondEnts) > 0 {
		posBefore = secondEnts[0].pos
	}
	r.st.mu.Lock()
	movesBefore := len(r.st.movePlayers)
	r.st.mu.Unlock()
	sc.cmd(fmt.Sprintf("/tp SecondTest %d %d %d", bx+8, by, bz))
	time.Sleep(2000 * time.Millisecond)
	secondEnts = r.entitiesOfType("minecraft:player:SecondTest")
	moved := false
	posAfter := posBefore
	if len(secondEnts) > 0 {
		posAfter = secondEnts[0].pos
		moved = posAfter.Sub(posBefore).Len() > 2
	}
	r.st.mu.Lock()
	otherMoves := 0
	for _, m := range r.st.movePlayers[movesBefore:] {
		if m.id != r.selfID && m.id != 0 {
			otherMoves++
		}
	}
	r.st.mu.Unlock()
	r.gfxCheck("multiplayer-movement-sync", moved || otherMoves > 0,
		fmt.Sprintf("posBefore=%.1f,%.1f,%.1f posAfter=%.1f,%.1f,%.1f otherMovePlayerPackets=%d",
			posBefore[0], posBefore[1], posBefore[2], posAfter[0], posAfter[1], posAfter[2], otherMoves))

	// Reconnect persistence: give second a diamond, disconnect,
	// rejoin with same identity, diamond must still be there.
	sc.cmd("/give SecondTest diamond 5")
	time.Sleep(1200 * time.Millisecond)
	sc.mu.Lock()
	diamondsBefore := sc.invItems["minecraft:diamond"]
	sc.mu.Unlock()
	sc.close()
	time.Sleep(1500 * time.Millisecond)
	sc2, err := dialSecond(r.addr, "SecondTest", "22222222-3333-4444-5555-666666666666")
	if err != nil {
		r.gfxCheck("multiplayer-reconnect-persist", false, fmt.Sprintf("rejoin error: %v", err))
		return
	}
	time.Sleep(2500 * time.Millisecond)
	sc2.mu.Lock()
	diamondsAfter := sc2.invItems["minecraft:diamond"]
	readErrs := sc2.readErrs
	sc2.mu.Unlock()
	r.gfxCheck("multiplayer-reconnect-persist", diamondsBefore >= 5 && diamondsAfter >= 5,
		fmt.Sprintf("diamond before disconnect=%d after rejoin=%d secondClientReadErrs=%d", diamondsBefore, diamondsAfter, readErrs))
	sc2.close()
	time.Sleep(800 * time.Millisecond)
}
