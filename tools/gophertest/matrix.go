package main

// Extensible scenario matrix (072-graphical-client): the core-loop
// checklist for driving velors toward vanilla, smallest to largest.
// Every entry is one checkable behaviour. Status:
//   automated  — driven + asserted by a scenario today
//   partial    — packet/metadata-level evidence only, or a subset
//   manual     — needs EXBY's phone / eyes (visual, feel, audio)
//   todo       — not covered yet; add a stage/check and flip it
// Coverage % = (automated + 0.5*partial) / total. It measures
// CHECK coverage, not vanilla completeness: a green automated
// entry can still hide a visual bug only the phone shows.
//
// To extend: add an entry here, add/extend a stage in
// graphicalScenario (stage id in Scenario), run
//   ./gophertest -gfx-matrix          (print + write MATRIX.md/json)
//   ../graphical-client/run.sh        (full run)
//   GFX_ONLY=chest,mob ../graphical-client/run.sh

import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"strings"
)

type gfxMatrixEntry struct {
	ID       string `json:"id"`
	Category string `json:"category"`
	Title    string `json:"title"`
	Status   string `json:"status"` // automated|partial|manual|todo
	Scenario string `json:"scenario"`
	Notes    string `json:"notes"`
}

var gfxMatrix = []gfxMatrixEntry{
	// Protocol / join (smallest)
	{"join.spawn", "protocol", "Join + spawn + pre-spawn chunks", "automated", "graphical:join", "LevelChunk burst captured pre-spawn"},
	{"join.heavy-stagger", "protocol", "Heavy join packets staggered, ordered", "automated", "default asserts", "AvailableCommands/Creative/CraftingData gaps"},
	{"join.decode-strict", "protocol", "Every server packet strictly decodes", "automated", "all", "0 decode errors, 0 unknown ids"},
	{"join.skin-relay", "protocol", "Own skin/cape relayed byte-exact", "automated", "skin, graphical:join", "Timing asserted in skin scenario"},
	{"join.commands", "protocol", "AvailableCommands complete", "partial", "graphical:join", "Count only; per-command args unchecked"},
	{"join.resource-packs", "protocol", "Resource pack stack / download", "todo", "", ""},
	{"join.reconnect", "protocol", "Reconnect restores player state", "automated", "graphical:multiplayer", "Second client disconnect/rejoin, diamond persists"},
	{"join.multiplayer", "protocol", "Second player visible, skin, movement", "automated", "graphical:multiplayer", "AddPlayer/skin/chat/movement sync asserted"},

	// Movement / physics
	{"move.walk", "movement", "Walk/sprint/sneak/swim/fly movement", "partial", "graphical:multiplayer", "Other-player movement sync; own walk physics manual"},
	{"move.fall-damage", "movement", "Fall damage vanilla amount", "automated", "full/phase2", "10-block fall"},
	{"move.collision", "movement", "Block collision, step, doors, slabs", "manual", "", "Phone feel"},
	{"move.elytra-vehicles", "movement", "Elytra, boats, minecarts, mounts", "todo", "", ""},
	{"move.knockback", "movement", "Knockback / velocity packets", "todo", "", ""},

	// Blocks / world interaction
	{"block.place-break", "blocks", "Place/break blocks, drops, tool speed", "partial", "full (chest place)", "Break + drop pickup not asserted"},
	{"block.update-sync", "blocks", "UpdateBlock sync to client", "automated", "graphical (world model)", ""},
	{"block.states", "blocks", "Block states (door open, lever, crop age)", "partial", "phase2 lever", "State decode via registry; few asserted"},
	{"block.block-entities", "blocks", "BlockActorData for containers/signs/beds", "partial", "graphical:chest,containers", "Chest BlockActorData; other containers open/content"},
	{"block.redstone", "blocks", "Redstone wire/lever/lamp on+off", "partial", "graphical:redstone", "Lever/wire/lamp+dispenser+hopper pass; repeater/comparator/piston FAIL wave2"},
	{"block.fluids", "blocks", "Water/lava flow, swimming, drowning", "todo", "", ""},
	{"block.falling", "blocks", "Sand/gravel falling, concrete powder", "todo", "", ""},
	{"block.fire-tnt", "blocks", "TNT prime/explode, fire spread", "partial", "graphical:tnt", "Prime/explode asserted; chain-prime FAIL wave2, animation manual"},
	{"block.plants", "blocks", "Crop growth, bonemeal, saplings/trees", "todo", "", ""},

	// Items / inventory / crafting
	{"inv.sync", "inventory", "InventoryContent/Slot sync, hotbar", "automated", "graphical HUD", ""},
	{"inv.stack-request", "inventory", "ItemStackRequest move/split/swap", "partial", "crafting", "Cursor paths covered"},
	{"craft.2x2", "crafting", "2x2 craft log->planks preview+take", "automated", "graphical:crafting", ""},
	{"craft.table", "crafting", "3x3 table, recipe book manual/auto/shift", "automated", "crafting", ""},
	{"craft.furnace", "crafting", "Furnace/blast/smoker smelting + fuel", "automated", "graphical:furnace", "Furnace/blast/smoker smelt + ContainerSetData bars"},
	{"craft.enchant-anvil", "crafting", "Enchanting, anvil, grindstone, smithing", "partial", "graphical:enchant", "Options packet pass; enchant NBT + anvil/grindstone preview FAIL wave2"},
	{"craft.brewing", "crafting", "Brewing stand potions", "partial", "graphical:containers", "Brewing stand opens; brew cycle not driven"},
	{"inv.creative", "inventory", "Creative menu contents + gamemode toggle", "partial", "graphical:creative", "Count + toggle; menu order manual"},
	{"inv.armor", "inventory", "Armor equip, protection, durability", "automated", "graphical:survival", "Chestplate armor slot + shield offhand equip"},

	// Containers
	{"cont.chest", "containers", "Chest open/close, entity id -1", "automated", "graphical:chest,containers", "Single/double/trapped, placed-empty, fresh-chunk loot check"},
	{"cont.all", "containers", "Barrel/shulker/ender/hopper/dispenser UIs", "automated", "graphical:containers", "Barrel/shulker/hopper/dispenser/dropper/trapped/crafter/stations open+slots"},
	{"cont.trade", "containers", "Villager + wandering trader trade UI", "automated", "phase2", "Trade execution todo"},

	// Entities / mobs
	{"mob.spawn-move", "mobs", "AddActor + movement sync", "automated", "graphical (entities)", ""},
	{"mob.death-loot", "mobs", "Melee death, loot drop, removal", "automated", "graphical:mob,species", "Pig/cow/chicken/zombie death+loot"},
	{"mob.skeleton-bow", "mobs", "Skeleton bow draw metadata + arrow", "partial", "graphical:mob", "Metadata only; pose manual"},
	{"mob.creeper-swell", "mobs", "Creeper swell metadata + hiss + boom", "partial", "graphical:mob", "Grow/flash manual"},
	{"mob.ai-goals", "mobs", "Mob AI goals per species (Horizon model)", "partial", "graphical:species", "16 species summon/move; per-goal depth manual"},
	{"mob.breed-tame", "mobs", "Breeding, taming, sitting, leash", "todo", "", ""},
	{"mob.villager", "mobs", "Villager professions, POI, restock, gossip", "partial", "phase2 trade", ""},
	{"mob.bosses", "mobs", "Ender dragon / wither / warden fights", "todo", "", ""},
	{"mob.projectiles", "mobs", "Arrows, tridents, potions, XP orbs", "partial", "graphical:mob,redstone", "Skeleton + dispenser arrows; trident/potion todo"},

	// Survival / player
	{"surv.health-hunger", "survival", "Health/hunger/saturation attributes + HUD", "automated", "graphical:survival", "Health/hunger/saturation attrs asserted"},
	{"surv.death-respawn", "survival", "Death screen flow + respawn restore", "automated", "death-respawn, graphical:respawn", ""},
	{"surv.sleep", "survival", "Bed sleep skips night", "automated", "phase2", ""},
	{"surv.xp-levels", "survival", "XP gain/levels/enchant cost", "automated", "graphical:survival", "/xp + /experience move level attr"},
	{"surv.effects", "survival", "Mob effects apply/expire + HUD icons", "automated", "graphical:survival", "/effect asserted; FAIL wave2 No player was found"},
	{"surv.combat", "survival", "PvP, crits, shield, armor reduction", "todo", "", ""},
	{"surv.spectator", "survival", "Spectator cannot damage/interact", "automated", "graphical:survival", "Spectator melee on sheep must not damage"},

	// Worldgen / structures / biomes
	{"gen.surface", "worldgen", "Surface terrain, biome at spawn", "partial", "graphical:join", "Visual vs BDS is genlab track"},
	{"gen.village", "worldgen", "Village locate, houses, villagers, paths", "partial", "graphical:village", "Flaws (dirt patch, torches) need eyes"},
	{"gen.structures-all", "worldgen", "All structures generate + loot", "automated", "graphical:structures", "Locate 18+3, visit nearest 3; 11/18 found wave2"},
	{"gen.caves-ores", "worldgen", "Caves, aquifers, ore distribution", "todo", "", "Cross-section snapshots can show"},
	{"gen.trees-features", "worldgen", "Trees/features vanilla placement", "partial", "graphical top/fpv", "Floating/broken trees visual"},
	{"gen.seed-determinism", "worldgen", "Same seed = same world; empty=random", "todo", "", ""},

	// Dimensions
	{"dim.nether", "dimensions", "Nether travel, chunks, mobs, lava sea", "partial", "graphical:dimension", "Latency measured"},
	{"dim.end", "dimensions", "End travel, island, portal return", "partial", "graphical:dimension", "Black-screen regression watch"},
	{"dim.portals", "dimensions", "Portal build/light/link coordinates", "automated", "graphical:portal", "Frame+fire+travel asserted; frame lights FAIL wave2"},
	{"dim.respawn-anchor-bed", "dimensions", "Bed/anchor spawn + explosion rules", "todo", "", ""},

	// Client visual / audio (mostly manual by nature)
	{"vis.skin", "visual", "Skin/cape render on player model", "manual", "graphical skin PNG", "Pixels automated; model manual"},
	{"vis.animations", "visual", "Entity/player animations play correctly", "manual", "metadata partial", "Animate/metadata counted headlessly"},
	{"vis.hud", "visual", "HUD hearts/hunger/hotbar/bossbar/title", "partial", "graphical HUD", "Values automated; look manual"},
	{"vis.particles-sound", "visual", "Particles + sounds on events", "partial", "graphical counters", "Presence counted; quality manual"},
	{"vis.lighting", "visual", "Block/sky light, day cycle, weather", "todo", "", "SetTime tracked; light levels unchecked"},
	{"vis.textures-models", "visual", "Vanilla textures/models via resource pack", "partial", "graphical renders", "Local pack only, never redistributed"},

	// Commands / gamerules / plugins
	{"cmd.core", "commands", "Core commands execute + output", "partial", "all scenarios", "list/tp/give/setblock/summon/locate/tps"},
	{"cmd.all", "commands", "Every vanilla command + selectors", "todo", "", "AvailableCommands diff vs vanilla"},
	{"cmd.gamerules", "commands", "Gamerules take effect", "todo", "", ""},
	{"plugin.events", "plugins", "Plugin events fire + cancel/mutate", "todo", "", "Catalog exists; wiring in progress"},
	{"plugin.host-api", "plugins", "Plugin host API actions apply in game", "todo", "", ""},

	{"cont.double-ender", "containers", "Double chest 54 + ender chest persist reopen", "automated", "graphical:containers", "Transfer round-trip via barrel too"},
	{"station.previews", "crafting", "Anvil/grindstone result previews", "automated", "graphical:enchant", "FAIL wave2: no preview slot sync"},
	{"mob.species", "mobs", "16 species summon + metadata + movement", "automated", "graphical:species", "Cow..goat rows smallest-to-largest"},
	{"block.piston-diode", "blocks", "Piston push, repeater, comparator container read", "automated", "graphical:redstone", "FAIL wave2: facing/diode output"},
	{"block.hopper-dispenser", "blocks", "Hopper transfer + dispenser fire", "automated", "graphical:redstone", "Chest->hopper->chest, arrow entity"},
	{"tnt.chain", "blocks", "Adjacent TNT chain-prime", "automated", "graphical:tnt", "FAIL wave2: second TNT stays"},
	{"gen.locate-all", "worldgen", "Locate every structure name", "automated", "graphical:structures", "buried_treasure/trial_chambers unknown wave2"},

	// Performance / persistence / scale
	{"perf.tps", "performance", "TPS/MSPT reported + healthy under load", "partial", "graphical:tps", "Idle only; load test todo"},
	{"perf.chunk-stream", "performance", "Chunk streaming while moving far + return", "automated", "graphical:structures", "Teleport far + return, LevelChunks flow"},
	{"perf.join-time", "performance", "Join-to-spawn latency", "partial", "graphical timings", ""},
	{"persist.save-load", "persistence", "World/player save + restart restore", "partial", "graphical:multiplayer", "Reconnect inventory; server-restart two-run todo"},
	{"persist.crash", "persistence", "No crash under scenario suite", "partial", "all", "Server log checked manually"},
}

func gfxCoverage() (pct float64, counts map[string]int, total int) {
	counts = map[string]int{}
	score := 0.0
	for _, e := range gfxMatrix {
		counts[e.Status]++
		total++
		switch e.Status {
		case "automated":
			score += 1
		case "partial":
			score += 0.5
		}
	}
	if total > 0 {
		pct = score / float64(total) * 100
	}
	return pct, counts, total
}

func gfxMatrixMarkdown() string {
	pct, counts, total := gfxCoverage()
	var b strings.Builder
	b.WriteString("# velors graphical QA scenario matrix\n\n")
	fmt.Fprintf(&b, "Check coverage: **%.1f%%** (%d entries: %d automated, %d partial, %d manual/phone, %d todo)\n\n",
		pct, total, counts["automated"], counts["partial"], counts["manual"], counts["todo"])
	b.WriteString("Coverage measures how much is *checked automatically*, not vanilla completeness. ")
	b.WriteString("Manual = EXBY's phone/eyes. Partial = packet/metadata evidence only.\n\n")
	cats := []string{}
	seen := map[string]bool{}
	for _, e := range gfxMatrix {
		if !seen[e.Category] {
			seen[e.Category] = true
			cats = append(cats, e.Category)
		}
	}
	for _, cat := range cats {
		fmt.Fprintf(&b, "## %s\n\n| id | check | status | scenario | notes |\n|---|---|---|---|---|\n", cat)
		for _, e := range gfxMatrix {
			if e.Category == cat {
				fmt.Fprintf(&b, "| %s | %s | %s | %s | %s |\n", e.ID, e.Title, e.Status, e.Scenario, e.Notes)
			}
		}
		b.WriteString("\n")
	}
	return b.String()
}

// printGfxMatrix writes MATRIX.md + matrix.json into dir and
// prints the coverage summary. Used by -gfx-matrix and reports.
func printGfxMatrix(dir string) {
	pct, counts, total := gfxCoverage()
	fmt.Printf("GFX matrix coverage %.1f%% (%d entries: %d automated, %d partial, %d manual, %d todo)\n",
		pct, total, counts["automated"], counts["partial"], counts["manual"], counts["todo"])
	// Per-category breakdown, smallest first as listed.
	catScore := map[string]float64{}
	catTotal := map[string]int{}
	var cats []string
	for _, e := range gfxMatrix {
		if catTotal[e.Category] == 0 {
			cats = append(cats, e.Category)
		}
		catTotal[e.Category]++
		if e.Status == "automated" {
			catScore[e.Category] += 1
		} else if e.Status == "partial" {
			catScore[e.Category] += 0.5
		}
	}
	sort.Strings(cats)
	for _, c := range cats {
		fmt.Printf("  %-14s %5.1f%% (%d entries)\n", c, catScore[c]/float64(catTotal[c])*100, catTotal[c])
	}
	if dir == "" {
		return
	}
	_ = os.MkdirAll(dir, 0o755)
	_ = os.WriteFile(filepath.Join(dir, "MATRIX.md"), []byte(gfxMatrixMarkdown()), 0o644)
	raw, err := json.MarshalIndent(map[string]any{
		"coverage_pct": pct, "counts": counts, "total": total, "entries": gfxMatrix,
	}, "", "  ")
	if err == nil {
		_ = os.WriteFile(filepath.Join(dir, "matrix.json"), raw, 0o644)
	}
}
