package main

// Semantic audit of the two heavy join packets that differ between
// velors 0.7.2 and bedrock-horizon (AvailableCommands, CraftingData).
// gophertunnel structurally decodes both cleanly, but the real
// client also validates semantics (enum/alias offsets, recipe
// network IDs, item runtime IDs, shaped dimensions, command-name
// casing) and disconnects with "broken packet" on violations.
// Run under -capture; anomalies print as AUDIT lines.

import (
	"fmt"
	"sort"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

var captureMode bool

func auditAvailableCommands(p *packet.AvailableCommands) {
	if !captureMode {
		return
	}
	var bad []string
	names := map[string]int{}
	var nameList []string
	for _, c := range p.Commands {
		names[c.Name]++
		nameList = append(nameList, c.Name)
		if c.Name != strings.ToLower(c.Name) {
			bad = append(bad, "uppercase-command:"+c.Name)
		}
		if c.AliasesOffset != 0xFFFFFFFF && int(c.AliasesOffset) >= len(p.Enums) {
			bad = append(bad, fmt.Sprintf("alias-offset-oob:%s=%d enums=%d", c.Name, c.AliasesOffset, len(p.Enums)))
		}
		for _, off := range c.ChainedSubcommandOffsets {
			if int(off) >= len(p.ChainedSubcommands) {
				bad = append(bad, fmt.Sprintf("chained-offset-oob:%s=%d chained=%d", c.Name, off, len(p.ChainedSubcommands)))
			}
		}
		if len(c.Overloads) == 0 {
			bad = append(bad, "no-overloads:"+c.Name)
		}
		for oi, ov := range c.Overloads {
			seenOptional := false
			for _, prm := range ov.Parameters {
				if prm.Optional {
					seenOptional = true
				} else if seenOptional {
					bad = append(bad, fmt.Sprintf("required-after-optional:%s/%d/%s", c.Name, oi, prm.Name))
				}
				switch {
				case prm.Type&protocol.CommandArgEnum != 0:
					idx := int(prm.Type & 0xFFFF)
					if idx >= len(p.Enums) {
						bad = append(bad, fmt.Sprintf("enum-index-oob:%s/%s type=%#x idx=%d enums=%d", c.Name, prm.Name, prm.Type, idx, len(p.Enums)))
					}
				case prm.Type&protocol.CommandArgSoftEnum != 0:
					idx := int(prm.Type & 0xFFFF)
					if idx >= len(p.DynamicEnums) {
						bad = append(bad, fmt.Sprintf("soft-enum-index-oob:%s/%s type=%#x idx=%d dyn=%d", c.Name, prm.Name, prm.Type, idx, len(p.DynamicEnums)))
					}
				case prm.Type&protocol.CommandArgValid == 0:
					bad = append(bad, fmt.Sprintf("param-type-no-valid-flag:%s/%s type=%#x", c.Name, prm.Name, prm.Type))
				}
			}
		}
	}
	for n, k := range names {
		if k > 1 {
			bad = append(bad, fmt.Sprintf("dup-command:%s x%d", n, k))
		}
	}
	enumTypes := map[string]int{}
	for _, e := range p.Enums {
		enumTypes[e.Type]++
		if len(e.ValueIndices) == 0 {
			bad = append(bad, "empty-enum:"+e.Type)
		}
		for _, vi := range e.ValueIndices {
			if int(vi) >= len(p.EnumValues) {
				bad = append(bad, fmt.Sprintf("enum-value-oob:%s idx=%d values=%d", e.Type, vi, len(p.EnumValues)))
			}
		}
	}
	for t, k := range enumTypes {
		if k > 1 {
			bad = append(bad, fmt.Sprintf("dup-enum-type:%s x%d", t, k))
		}
	}
	sort.Strings(nameList)
	fmt.Printf("AUDIT AvailableCommands commands=%d enums=%d enumValues=%d chained=%d chainedValues=%d suffixes=%d dynamicEnums=%d constraints=%d anomalies=%d\n",
		len(p.Commands), len(p.Enums), len(p.EnumValues), len(p.ChainedSubcommands),
		len(p.ChainedSubcommandValues), len(p.Suffixes), len(p.DynamicEnums), len(p.Constraints), len(bad))
	fmt.Printf("AUDIT command-names=%s\n", strings.Join(nameList, ","))
	for i, b := range bad {
		if i >= 30 {
			fmt.Printf("AUDIT ... +%d more\n", len(bad)-30)
			break
		}
		fmt.Println("AUDIT-BAD", b)
	}
}

func auditCraftingData(st *state, p *packet.CraftingData) {
	if !captureMode {
		return
	}
	var bad []string
	types := map[string]int{}
	blocks := map[string]int{}
	netIDs := map[uint32]string{}
	recipeIDs := map[string]int{}
	known := func(id int32) bool {
		_, ok := st.itemNames[id]
		return ok
	}
	checkInputs := func(rid string, ins []protocol.ItemDescriptorCount) {
		for _, in := range ins {
			switch d := in.Descriptor.(type) {
			case *protocol.DefaultItemDescriptor:
				if d.NetworkID != 0 && !known(int32(d.NetworkID)) {
					bad = append(bad, fmt.Sprintf("input-unknown-item:%s net=%d meta=%d", rid, d.NetworkID, d.MetadataValue))
				}
			case *protocol.InvalidItemDescriptor:
			default:
				bad = append(bad, fmt.Sprintf("input-descriptor-type:%s %T", rid, d))
			}
			if in.Count < 0 || in.Count > 64 {
				bad = append(bad, fmt.Sprintf("input-count:%s count=%d", rid, in.Count))
			}
		}
	}
	checkOutputs := func(rid string, outs []protocol.ItemStack) {
		if len(outs) == 0 {
			bad = append(bad, "no-output:"+rid)
		}
		for _, o := range outs {
			if o.NetworkID == 0 || !known(o.NetworkID) {
				bad = append(bad, fmt.Sprintf("output-unknown-item:%s net=%d", rid, o.NetworkID))
			}
			if o.Count == 0 || o.Count > 64 {
				bad = append(bad, fmt.Sprintf("output-count:%s net=%d count=%d", rid, o.NetworkID, o.Count))
			}
		}
	}
	regNet := func(rid string, net uint32) {
		if net == 0 {
			bad = append(bad, "netid-zero:"+rid)
		}
		if prev, dup := netIDs[net]; dup {
			bad = append(bad, fmt.Sprintf("netid-dup:%d %s + %s", net, prev, rid))
		}
		netIDs[net] = rid
	}
	regID := func(rid string) {
		if rid == "" {
			bad = append(bad, "empty-recipe-id")
		}
		recipeIDs[rid]++
	}
	for _, r := range p.Recipes {
		switch rec := r.(type) {
		case *protocol.ShapelessRecipe:
			types["shapeless"]++
			blocks[rec.Block]++
			regID(rec.RecipeID)
			regNet(rec.RecipeID, rec.RecipeNetworkID)
			checkInputs(rec.RecipeID, rec.Input)
			checkOutputs(rec.RecipeID, rec.Output)
		case *protocol.ShapedRecipe:
			types["shaped"]++
			blocks[rec.Block]++
			regID(rec.RecipeID)
			regNet(rec.RecipeID, rec.RecipeNetworkID)
			if int(rec.Width*rec.Height) != len(rec.Input) {
				bad = append(bad, fmt.Sprintf("shaped-dims:%s %dx%d inputs=%d", rec.RecipeID, rec.Width, rec.Height, len(rec.Input)))
			}
			if rec.Width > 3 || rec.Height > 3 || rec.Width < 1 || rec.Height < 1 {
				bad = append(bad, fmt.Sprintf("shaped-size:%s %dx%d block=%s", rec.RecipeID, rec.Width, rec.Height, rec.Block))
			}
			checkInputs(rec.RecipeID, rec.Input)
			checkOutputs(rec.RecipeID, rec.Output)
		case *protocol.FurnaceRecipe:
			types["furnace"]++
			blocks[rec.Block]++
			if !known(rec.InputType.NetworkID) {
				bad = append(bad, fmt.Sprintf("furnace-input-unknown:net=%d block=%s", rec.InputType.NetworkID, rec.Block))
			}
			checkOutputs("furnace:"+rec.Block, []protocol.ItemStack{rec.Output})
		case *protocol.FurnaceDataRecipe:
			types["furnace-data"]++
			blocks[rec.Block]++
			checkOutputs("furnace-data:"+rec.Block, []protocol.ItemStack{rec.Output})
		case *protocol.MultiRecipe:
			types["multi"]++
			regNet("multi", rec.RecipeNetworkID)
		case *protocol.ShulkerBoxRecipe:
			types["shulker"]++
			blocks[rec.Block]++
			regID(rec.RecipeID)
			regNet(rec.RecipeID, rec.RecipeNetworkID)
			checkInputs(rec.RecipeID, rec.Input)
			checkOutputs(rec.RecipeID, rec.Output)
		case *protocol.SmithingTransformRecipe:
			types["smithing-transform"]++
			blocks[rec.Block]++
			regID(rec.RecipeID)
			regNet(rec.RecipeID, rec.RecipeNetworkID)
			checkInputs(rec.RecipeID, []protocol.ItemDescriptorCount{rec.Template, rec.Base, rec.Addition})
			checkOutputs(rec.RecipeID, []protocol.ItemStack{rec.Result})
		case *protocol.SmithingTrimRecipe:
			types["smithing-trim"]++
			blocks[rec.Block]++
			regID(rec.RecipeID)
			regNet(rec.RecipeID, rec.RecipeNetworkID)
			checkInputs(rec.RecipeID, []protocol.ItemDescriptorCount{rec.Template, rec.Base, rec.Addition})
		default:
			types[fmt.Sprintf("%T", r)]++
			bad = append(bad, fmt.Sprintf("recipe-type:%T", r))
		}
	}
	dupIDs := 0
	for id, k := range recipeIDs {
		if k > 1 {
			dupIDs++
			if dupIDs <= 10 {
				bad = append(bad, fmt.Sprintf("dup-recipe-id:%s x%d", id, k))
			}
		}
	}
	fmt.Printf("AUDIT CraftingData recipes=%d types=%v blocks=%v potion=%d potionContainer=%d materialReducers=%d clear=%v dupRecipeIDs=%d anomalies=%d\n",
		len(p.Recipes), types, blocks, len(p.PotionRecipes),
		len(p.PotionContainerChangeRecipes), len(p.MaterialReducers), p.ClearRecipes, dupIDs, len(bad))
	for i, b := range bad {
		if i >= 40 {
			fmt.Printf("AUDIT ... +%d more\n", len(bad)-40)
			break
		}
		fmt.Println("AUDIT-BAD", b)
	}
}
