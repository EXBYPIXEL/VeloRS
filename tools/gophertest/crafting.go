package main

// Crafting scenario (0.7.2, worker F): drives the real
// ItemStackRequest crafting paths a phone client uses, while the
// main read loop strictly decodes every server packet (decode
// errors fail the run). Covers: open player inventory (Interact
// open-inventory), 2x2 grid place + output preview + take output
// to cursor + place into inventory, recipe-book manual craft
// (fills grid) and auto/shift craft, crafting-table open (block
// container, entity id must be -1), 3x3 ingredient place, preview,
// take output, shift-craft output straight into the inventory,
// recipe-book at the table, close, and finally a recipe-book
// request that must FAIL server-side (unknown recipe id) — its
// ItemStackResponse must still decode (non-OK status carries no
// container info on the wire; trailing bytes = broken packet).
//
// Needs op (give/setblock/gamemode) + throwaway world, like full.

import (
	"fmt"
	"math"
	"time"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// FullContainerName ids used below (protocol/container.go).
const (
	cCombined = 12 // combined hotbar+inventory
	cCraftIn  = 13 // crafting_input
	cCraftOut = 14 // crafting_output_preview
	cCursor   = 59
)

func (r *stepRunner) check(name string, ok bool, detail string) {
	fmt.Printf("CRAFTCHECK %s ok=%v (%s)\n", name, ok, detail)
	r.st.mu.Lock()
	r.st.craftChecks = append(r.st.craftChecks, assertion{name, ok, detail})
	r.st.mu.Unlock()
}

func (r *stepRunner) waitFor(desc string, timeout time.Duration, cond func(*state) bool) bool {
	deadline := time.Now().Add(timeout)
	for time.Now().Before(deadline) {
		r.st.mu.Lock()
		ok := cond(r.st)
		r.st.mu.Unlock()
		if ok {
			return true
		}
		time.Sleep(100 * time.Millisecond)
	}
	fmt.Println("CRAFT WAIT TIMEOUT:", desc)
	return false
}

func slotInfo(container, slot byte, stackID int32) protocol.StackRequestSlotInfo {
	return protocol.StackRequestSlotInfo{
		Container:      protocol.FullContainerName{ContainerID: container},
		Slot:           slot,
		StackNetworkID: stackID,
	}
}

// sendRequest sends one ItemStackRequest and waits for its
// ItemStackResponse. Returns the response, or nil on timeout
// (e.g. the response packet failed to decode — broken packet).
func (r *stepRunner) sendRequest(desc string, actions ...protocol.StackRequestAction) *stackResp {
	r.reqID--
	id := r.reqID
	fmt.Printf("STEP stack-request %s id=%d actions=%d\n", desc, id, len(actions))
	_ = r.conn.WritePacket(&packet.ItemStackRequest{
		Requests: []protocol.ItemStackRequest{{
			RequestID: id,
			Actions:   actions,
		}},
	})
	var found *stackResp
	r.waitFor("response "+desc, 4*time.Second, func(st *state) bool {
		for i := range st.responses {
			if st.responses[i].id == id {
				cp := st.responses[i]
				found = &cp
				return true
			}
		}
		return false
	})
	if found == nil {
		fmt.Printf("CRAFT NO RESPONSE for %s id=%d (decode error / broken packet?)\n", desc, id)
	}
	// Let follow-up sync packets (InventoryContent/Slot preview) land.
	time.Sleep(350 * time.Millisecond)
	return found
}

func moveAction(count byte, src, dst protocol.StackRequestSlotInfo) protocol.StackRequestAction {
	a := &protocol.PlaceStackRequestAction{}
	a.Count, a.Source, a.Destination = count, src, dst
	return a
}

// invSlot finds a player-inventory slot (window 0, combined
// container) holding name with at least min count.
func (r *stepRunner) invSlot(name string, min int) (byte, int, int32, bool) {
	r.st.mu.Lock()
	defer r.st.mu.Unlock()
	for key, content := range r.st.invContents {
		if key>>8 != 0 || len(content) != 36 {
			continue
		}
		for i, it := range content {
			if r.st.itemNames[it.Stack.NetworkID] == name && int(it.Stack.Count) >= min {
				return byte(i), int(it.Stack.Count), it.StackNetworkID, true
			}
		}
	}
	return 0, 0, 0, false
}

func (r *stepRunner) invTotal(name string) int {
	r.st.mu.Lock()
	defer r.st.mu.Unlock()
	total := 0
	for key, content := range r.st.invContents {
		if key>>8 != 0 || len(content) != 36 {
			continue
		}
		for _, it := range content {
			if r.st.itemNames[it.Stack.NetworkID] == name {
				total += int(it.Stack.Count)
			}
		}
	}
	return total
}

func (r *stepRunner) emptyInvSlot() (byte, bool) {
	r.st.mu.Lock()
	defer r.st.mu.Unlock()
	for key, content := range r.st.invContents {
		if key>>8 != 0 || len(content) != 36 {
			continue
		}
		for i, it := range content {
			if i >= 9 && it.Stack.NetworkID == 0 {
				return byte(i), true
			}
		}
	}
	return 0, false
}

// preview returns the last crafting-output preview item seen on
// any window (UI window 124 for 2x2, table window for 3x3).
func (r *stepRunner) preview() (string, int) {
	r.st.mu.Lock()
	defer r.st.mu.Unlock()
	best := ""
	count := 0
	for key, it := range r.st.slotItems {
		var window, container, slot int
		if _, err := fmt.Sscanf(key, "%d/%d/%d", &window, &container, &slot); err == nil &&
			container == cCraftOut && slot == 0 {
			best = r.st.itemNames[it.Stack.NetworkID]
			count = int(it.Stack.Count)
		}
	}
	return best, count
}

func (r *stepRunner) waitPreview(name string, count int) bool {
	return r.waitFor(fmt.Sprintf("preview %s x%d", name, count), 4*time.Second,
		func(st *state) bool {
			for key, it := range st.slotItems {
				var window, container, slot int
				if _, err := fmt.Sscanf(key, "%d/%d/%d", &window, &container, &slot); err == nil &&
					container == cCraftOut && slot == 0 &&
					st.itemNames[it.Stack.NetworkID] == name &&
					int(it.Stack.Count) == count {
					return true
				}
			}
			return false
		})
}

func (r *stepRunner) craftingScenario() {
	bx := int(math.Floor(float64(r.pos[0])))
	by := int(math.Floor(float64(r.pos[1])))
	bz := int(math.Floor(float64(r.pos[2])))

	fmt.Println("STEP crafting: waiting for CraftingData (spawn+12s)")
	time.Sleep(13 * time.Second)
	r.cmd("/gamemode survival")
	r.cmd("/clear " + r.name)
	r.cmd("/give " + r.name + " oak_log 16")
	time.Sleep(800 * time.Millisecond)

	// --- open player inventory (Interact open-inventory) ---
	opensBefore := 0
	r.st.mu.Lock()
	opensBefore = len(r.st.containerOpens)
	r.st.mu.Unlock()
	_ = r.conn.WritePacket(&packet.Interact{
		ActionType:            packet.InteractActionOpenInventory,
		TargetEntityRuntimeID: r.selfID,
	})
	opened := r.waitFor("inventory ContainerOpen", 4*time.Second, func(st *state) bool {
		return len(st.containerOpens) > opensBefore
	})
	r.check("open-inventory", opened, "ContainerOpen after Interact open-inventory")

	// --- 2x2: place 1 oak_log in grid slot 28, preview planks ---
	logSlot, _, logID, ok := r.invSlot("minecraft:oak_log", 1)
	r.check("have-oak-log", ok, fmt.Sprintf("slot=%d", logSlot))
	resp := r.sendRequest("2x2 place log",
		moveAction(1, slotInfo(cCombined, logSlot, logID), slotInfo(cCraftIn, 28, 0)))
	r.check("2x2-place-response", resp != nil && resp.status == 0,
		fmt.Sprintf("resp=%+v", resp))
	r.check("2x2-preview-planks", r.waitPreview("minecraft:oak_planks", 4),
		"crafting_output_preview = oak_planks x4")

	// --- take output to cursor, place cursor into inventory ---
	planksBefore := r.invTotal("minecraft:oak_planks")
	resp = r.sendRequest("2x2 take output",
		moveAction(4, slotInfo(cCraftOut, 0, 0), slotInfo(cCursor, 0, 0)))
	r.check("2x2-take-response", resp != nil && resp.status == 0,
		fmt.Sprintf("resp=%+v", resp))
	dst, _ := r.emptyInvSlot()
	resp = r.sendRequest("cursor to inventory",
		moveAction(4, slotInfo(cCursor, 0, 0), slotInfo(cCombined, dst, 0)))
	r.check("cursor-place-response", resp != nil && resp.status == 0,
		fmt.Sprintf("resp=%+v", resp))
	// Inventory content may only refresh on the next sync; the
	// response above is the authoritative ack. Give a sync a
	// chance via a harmless recipe-book fail at the end instead.
	_ = planksBefore

	// --- recipe book manual (inventory): fills the 2x2 grid ---
	r.st.mu.Lock()
	planksRecipe := r.st.recipeByOut["minecraft:oak_planks"]
	stickRecipe := r.st.recipeByOut["minecraft:stick"]
	r.st.mu.Unlock()
	r.check("recipe-ids-known", planksRecipe != 0 && stickRecipe != 0,
		fmt.Sprintf("planks=%d stick=%d", planksRecipe, stickRecipe))
	resp = r.sendRequest("recipe-book manual planks",
		&protocol.CraftRecipeStackRequestAction{
			RecipeNetworkID: planksRecipe, NumberOfCrafts: 1,
		})
	r.check("recipe-book-manual-response", resp != nil && resp.status == 0,
		fmt.Sprintf("resp=%+v", resp))
	// Grid filled (UI slot 28 = oak_log). Note: server sends
	// no crafting_output_preview InventorySlot after a
	// recipe-book fill (only apply_stack_requests refreshes
	// the 2x2 preview); the real client computes the preview
	// locally from CraftingData. Hook documented in
	// PARALLEL_NOTES 072-crafting-packet.
	gridFilled := r.waitFor("recipe-book grid filled", 4*time.Second,
		func(st *state) bool {
			it, ok := st.slotItems["124/0/28"]
			if !ok {
				it, ok = st.slotItems["124/13/28"]
			}
			return ok && st.itemNames[it.Stack.NetworkID] == "minecraft:oak_log"
		})
	r.check("recipe-book-manual-grid-filled", gridFilled,
		"recipe book filled 2x2 grid slot 28 with oak_log")
	resp = r.sendRequest("recipe-book take output",
		moveAction(4, slotInfo(cCraftOut, 0, 0), slotInfo(cCursor, 0, 0)))
	r.check("recipe-book-take-response", resp != nil && resp.status == 0,
		fmt.Sprintf("resp=%+v", resp))
	dst, _ = r.emptyInvSlot()
	r.sendRequest("cursor to inventory 2",
		moveAction(4, slotInfo(cCursor, 0, 0), slotInfo(cCombined, dst, 0)))

	// --- recipe book auto / shift-craft (inventory) ---
	// Ingredient descriptor: oak_log network id from item table.
	var logNetID int32
	r.st.mu.Lock()
	for id, name := range r.st.itemNames {
		if name == "minecraft:oak_log" {
			logNetID = id
		}
	}
	r.st.mu.Unlock()
	resp = r.sendRequest("recipe-book auto planks x2",
		&protocol.AutoCraftRecipeStackRequestAction{
			RecipeNetworkID: planksRecipe,
			NumberOfCrafts:  2,
			TimesCrafted:    2,
			Ingredients: []protocol.ItemDescriptorCount{{
				Descriptor: &protocol.DefaultItemDescriptor{
					NetworkID: int16(logNetID), MetadataValue: 32767,
				},
				Count: 2,
			}},
		})
	r.check("recipe-book-auto-response", resp != nil && resp.status == 0,
		fmt.Sprintf("resp=%+v", resp))

	// Close the player-inventory window first (real client
	// handshake); otherwise the table open queues behind the
	// close ack and never lands during the scenario.
	r.st.mu.Lock()
	invWin := r.st.lastContainer
	r.st.mu.Unlock()
	if invWin != nil {
		_ = r.conn.WritePacket(&packet.ContainerClose{
			WindowID: invWin.windowID, ContainerType: invWin.typ,
		})
		time.Sleep(700 * time.Millisecond)
	}

	// --- crafting table: place, open, 3x3 sticks ---
	r.cmd("/give " + r.name + " oak_planks 32")
	r.cmd(fmt.Sprintf("/setblock %d %d %d crafting_table", bx+1, by, bz))
	time.Sleep(800 * time.Millisecond)
	tablePos := protocol.BlockPos{int32(bx + 1), int32(by), int32(bz)}
	r.useItem(protocol.UseItemActionClickBlock, tablePos, 1)
	tableOpened := r.waitFor("table ContainerOpen", 4*time.Second, func(st *state) bool {
		for _, o := range st.containerOpens {
			if o.pos == tablePos && o.typ == protocol.ContainerTypeWorkbench {
				return true
			}
		}
		return false
	})
	r.check("open-crafting-table", tableOpened,
		fmt.Sprintf("ContainerOpen workbench at %v", tablePos))
	r.st.mu.Lock()
	var tableEntity int64 = 999
	for _, o := range r.st.containerOpens {
		if o.pos == tablePos {
			tableEntity = o.entityID
		}
	}
	r.st.mu.Unlock()
	r.check("table-open-entity-minus-one", tableEntity == -1,
		fmt.Sprintf("ContainerEntityUniqueID=%d want -1 for block container", tableEntity))

	// Place 8 planks in grid cells 32 (top-middle column start)
	// and 35 (below it): sticks recipe. Each move triggers
	// sync_container InventoryContent carrying the grid items —
	// the packet that must decode with real stack ids present.
	plankSlot, _, plankID, ok := r.invSlot("minecraft:oak_planks", 16)
	r.check("have-planks", ok, fmt.Sprintf("slot=%d", plankSlot))
	resp = r.sendRequest("table place planks cell32",
		moveAction(8, slotInfo(cCombined, plankSlot, plankID), slotInfo(cCraftIn, 32, 0)))
	r.check("table-place1-response", resp != nil && resp.status == 0,
		fmt.Sprintf("resp=%+v", resp))
	plankSlot, _, plankID, _ = r.invSlot("minecraft:oak_planks", 8)
	resp = r.sendRequest("table place planks cell35",
		moveAction(8, slotInfo(cCombined, plankSlot, plankID), slotInfo(cCraftIn, 35, 0)))
	r.check("table-place2-response", resp != nil && resp.status == 0,
		fmt.Sprintf("resp=%+v", resp))
	r.check("table-preview-sticks", r.waitPreview("minecraft:stick", 4),
		"crafting_output_preview = stick x4")

	// Take one output to cursor.
	resp = r.sendRequest("table take output",
		moveAction(4, slotInfo(cCraftOut, 0, 0), slotInfo(cCursor, 0, 0)))
	r.check("table-take-response", resp != nil && resp.status == 0,
		fmt.Sprintf("resp=%+v", resp))
	dst, _ = r.emptyInvSlot()
	r.sendRequest("sticks cursor to inventory",
		moveAction(4, slotInfo(cCursor, 0, 0), slotInfo(cCombined, dst, 0)))

	// Shift-craft: take remaining output straight into inventory
	// (count 64 = as many as the grid can produce).
	sticksBefore := r.invTotal("minecraft:stick")
	dst, _ = r.emptyInvSlot()
	resp = r.sendRequest("table shift-craft output",
		moveAction(64, slotInfo(cCraftOut, 0, 0), slotInfo(cCombined, dst, 0)))
	r.check("table-shift-craft-response", resp != nil && resp.status == 0,
		fmt.Sprintf("resp=%+v sticksBefore=%d", resp, sticksBefore))

	// Recipe book at the table (manual fills grid, auto crafts).
	resp = r.sendRequest("table recipe-book manual sticks",
		&protocol.CraftRecipeStackRequestAction{
			RecipeNetworkID: stickRecipe, NumberOfCrafts: 1,
		})
	r.check("table-recipe-book-response", resp != nil && resp.status == 0,
		fmt.Sprintf("resp=%+v", resp))
	resp = r.sendRequest("table recipe-book auto sticks",
		&protocol.AutoCraftRecipeStackRequestAction{
			RecipeNetworkID: stickRecipe,
			NumberOfCrafts:  1,
			TimesCrafted:    1,
		})
	r.check("table-recipe-book-auto-response", resp != nil && resp.status == 0,
		fmt.Sprintf("resp=%+v", resp))

	// Close the table.
	r.st.mu.Lock()
	last := r.st.lastContainer
	r.st.mu.Unlock()
	if last != nil {
		_ = r.conn.WritePacket(&packet.ContainerClose{
			WindowID: last.windowID, ContainerType: last.typ,
		})
		time.Sleep(600 * time.Millisecond)
	}

	// --- failing recipe-book request: response must decode ---
	// Unknown recipe id + a move action (touched slots), like a
	// real client click the server cannot fulfil. Non-OK
	// ItemStackResponse carries NO container info; any trailing
	// bytes are a broken packet on the real client.
	dst, _ = r.emptyInvSlot()
	resp = r.sendRequest("recipe-book bogus recipe (must fail cleanly)",
		&protocol.CraftRecipeStackRequestAction{
			RecipeNetworkID: 999999, NumberOfCrafts: 1,
		},
		moveAction(1, slotInfo(cCursor, 0, 0), slotInfo(cCombined, dst, 0)),
	)
	r.check("recipe-book-fail-response-decodes",
		resp != nil && resp.status != 0,
		fmt.Sprintf("resp=%+v want decoded non-OK status", resp))

	fmt.Println("CRAFTING SCENARIO DONE")
}

func assertCrafting(st *state, add func(string, bool, string)) {
	st.mu.Lock()
	defer st.mu.Unlock()
	add("craft-data-recipes", st.craftingRecipes > 0,
		fmt.Sprintf("CraftingData recipes=%d", st.craftingRecipes))
	for _, c := range st.craftChecks {
		add("craft:"+c.name, c.ok, c.detail)
	}
	if len(st.craftChecks) == 0 {
		add("craft:checks-ran", false, "no crafting checks recorded")
	}
}
