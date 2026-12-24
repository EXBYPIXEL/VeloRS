package main

// Extended goal sets: every Bedrock goal constructor that
// can run on the extended snapshot + decision intents,
// assigned to the species that carry it in vanilla
// Bedrock, with BDS default configs (same policy as the
// original 40 in buildGoals). Goals not assigned here
// are listed with their blocker in README.md; they are
// not faked with inert constructors.

import (
	"strings"

	"github.com/helix-bedrock/entity/behavior"
	"github.com/helix-bedrock/entity/goal"
)

func addExtraGoals(w *world, m *mob, add func(int32, goal.Goal)) {
	kind := shortKind(m.kind)
	cat := m.snap.Category
	beh := m.snap.Behavior
	is := func(kinds ...string) bool { return m.kindIs(kinds...) }

	// ---- look / movement generics ----
	add(9, behavior.NewLookAt(w, m, behavior.DefaultLookAt()))
	if cat == "hostile" || cat == "neutral" || is("wolf", "cat", "fox") {
		add(8, behavior.NewLookAtTarget(w, m, behavior.DefaultLookAtTarget()))
	}
	if is("villager", "wandering_trader") {
		add(2, behavior.NewLookAtTrading(w, m, behavior.DefaultLookAt()))
	}
	if is("cat", "wolf", "parrot") {
		add(10, behavior.NewRandomLookSit(w, m, behavior.DefaultRandomLookSit()))
	}
	if beh == "ranged" || is("pillager", "witch", "drowned", "piglin",
		"creeper", "spider", "cave_spider") {
		// DefaultMoveTowardsTarget has WithinRadius 0, which
		// only starts on a target at the mob's exact position:
		// the goal never ran. Vanilla species JSON sets a
		// real radius (creeper/spider 32, ranged 16).
		cfg := behavior.DefaultMoveTowardsTarget()
		cfg.WithinRadius = 16
		if is("creeper", "spider", "cave_spider") {
			cfg.WithinRadius = 32
		}
		add(4, behavior.NewMoveTowardsTarget(w, m, cfg))
	}
	if is("horse", "donkey", "mule", "llama", "trader_llama", "camel",
		"pig", "strider", "skeleton_horse", "zombie_horse") {
		add(6, behavior.NewMountPathing(w, m, behavior.DefaultMountPathing()))
	}
	if is("horse", "donkey", "mule", "llama", "trader_llama", "camel") {
		add(3, behavior.NewPlayerRideTamed(w, m))
		add(4, behavior.NewRunAroundLikeCrazy(w, m, 1.2))
	}
	if is("pig", "strider") {
		add(3, behavior.NewControlledByPlayer(w, m,
			behavior.DefaultControlledByPlayer()))
	}
	// Home/dwelling restriction: bees, turtles, villagers,
	// golems walk back toward home.
	if is("bee", "turtle", "villager", "wandering_trader",
		"iron_golem", "snow_golem", "cat", "wolf") {
		add(6, behavior.NewTowardsHome(w, m, 1))
	}
	if is("villager", "wandering_trader", "iron_golem") {
		add(6, behavior.NewTowardsDwelling(w, m, 1))
	}
	// Sun flee/restrict: undead that burn.
	if is("zombie", "husk", "drowned", "zombie_villager",
		"skeleton", "stray", "bogged", "wither_skeleton",
		"zombified_piglin", "phantom") {
		add(3, behavior.NewFleeSun(w, m, behavior.DefaultFleeSun()))
		add(4, behavior.NewRestrictSun(w, m))
	}
	if is("villager", "wandering_trader", "piglin", "zombie", "husk",
		"drowned", "zombie_villager", "vindicator") {
		// Door goals share the path door scan.
		if is("villager", "wandering_trader", "piglin") {
			add(5, behavior.NewOpenDoor(w, m, behavior.DefaultOpenDoor()))
		}
		if is("zombie", "husk", "drowned", "zombie_villager", "vindicator") {
			add(5, behavior.NewBreakDoor(w, m))
		}
		add(6, behavior.NewRestrictOpenDoor(w, m))
		add(5, behavior.NewDoorInteract(w, m))
	}
	if is("goat", "llama", "trader_llama", "camel") {
		cfg := behavior.TargetWhenPushedConfig{}
		cfg.EntityTypes = []behavior.EntityType{
			{Filters: filterPlayer, MaxDist: 16, MaxHeight: -1}}
		add(2, behavior.NewTargetWhenPushed(w, m, cfg))
	}
	// Aquatic movement.
	if beh == "swim" || is("dolphin", "axolotl", "turtle", "tadpole",
		"guardian", "elder_guardian", "frog") {
		add(6, behavior.NewSwimWander(w, m, behavior.DefaultSwimWander()))
	}
	if is("dolphin") {
		add(5, behavior.NewRandomBreach(w, m, behavior.DefaultRandomBreach()))
		add(4, behavior.NewSwimWithEntity(w, m, behavior.DefaultSwimWithEntity()))
		add(6, behavior.NewPlay(w, m, behavior.DefaultPlay()))
		add(3, behavior.NewFindUnderwaterTreasure(w, m,
			behavior.DefaultFindUnderwaterTreasure()))
	}
	if is("turtle", "axolotl", "dolphin", "frog", "tadpole") {
		add(4, behavior.NewSwimUpForBreath(w, m,
			behavior.DefaultSwimUpForBreath()))
	}
	if is("strider") {
		add(4, behavior.NewRiseToLiquidLevel(w, m,
			behavior.DefaultRiseToLiquidLevel()))
		liq := behavior.DefaultMoveToLiquid
		add(5, behavior.NewMoveToLiquid(w, m, liq))
	}
	if is("axolotl", "turtle", "frog", "tadpole", "dolphin") {
		add(5, behavior.NewMoveToLand(w, m, behavior.DefaultMoveTo()))
	}
	if is("guardian", "elder_guardian", "axolotl", "turtle") {
		add(5, behavior.NewMoveToLiquid(w, m, behavior.DefaultMoveToWater))
	}
	if is("bee", "allay", "parrot", "bat", "vex", "blaze", "ghast",
		"wither", "breeze") {
		add(8, behavior.NewHover(w, m, behavior.DefaultHover()))
	}
	if is("ghast", "blaze", "wither", "phantom", "vex", "allay") {
		add(7, behavior.NewFloatWander(w, m, behavior.DefaultFloatWander()))
	}
	if is("breeze", "wither", "phantom", "vex") {
		add(5, behavior.NewMoveAroundTarget(w, m,
			behavior.DefaultMoveAroundTarget()))
	}
	// Avoid blocks: piglin/hoglin soul fire + warped fungus,
	// enderman water, strider water.
	avoidBlocks := func(blocks ...string) {
		cfg := behavior.DefaultAvoidBlock()
		cfg.TargetBlocks = blocks
		add(3, behavior.NewAvoidBlock(w, m, cfg))
	}
	switch kind {
	case "piglin", "piglin_brute":
		avoidBlocks("minecraft:soul_fire", "minecraft:soul_campfire",
			"minecraft:soul_torch", "minecraft:soul_lantern")
	case "hoglin", "zoglin":
		avoidBlocks("minecraft:warped_fungus")
	case "strider", "enderman", "blaze", "magma_cube":
		avoidBlocks("minecraft:water", "minecraft:flowing_water")
	case "snow_golem":
		avoidBlocks("minecraft:water", "minecraft:flowing_water",
			"minecraft:lava", "minecraft:flowing_lava")
	}
	if is("zombie", "husk", "drowned", "skeleton", "stray", "bogged",
		"creeper", "spider", "cave_spider", "enderman", "witch",
		"pillager", "vindicator", "evocation_illager", "illusioner",
		"ravager", "silverfish", "endermite", "warden", "breeze",
		"piglin", "piglin_brute", "hoglin", "zoglin", "zombified_piglin",
		"wither_skeleton", "zombie_villager", "guardian", "elder_guardian",
		"shulker", "phantom", "blaze", "ghast", "magma_cube", "slime") {
		add(8, behavior.NewMoveToRandomBlock(w, m,
			behavior.DefaultMoveToRandomBlock()))
	}
	// move_to_block: bee to flower/hive, turtle to sand is
	// lay_egg; frog to lily, sniffer to sniff spots.
	if is("bee") {
		cfg := behavior.DefaultMoveToBlock()
		cfg.TargetBlocks = []string{"minecraft:bee_nest", "minecraft:beehive"}
		add(5, behavior.NewMoveToBlock(w, m, cfg))
		add(4, behavior.NewGoHome(w, m, behavior.DefaultGoHome()))
	}
	if is("turtle", "frog") {
		cfg := behavior.DefaultMoveToBlock()
		cfg.TargetBlocks = []string{"minecraft:sand", "minecraft:lily_pad"}
		add(5, behavior.NewMoveToBlock(w, m, cfg))
	}
	if is("ocelot", "cat") {
		add(6, behavior.NewOcelotSitOnBlock(w, m, behavior.DefaultMoveTo()))
	}
	if is("frog", "goat") {
		cfg := behavior.DefaultJumpToBlock()
		add(5, behavior.NewJumpToBlock(w, m, cfg))
	}
	if is("sniffer") {
		add(5, behavior.NewRandomSearchAndDig(w, m,
			behavior.DefaultRandomSearchAndDig()))
	}
	if is("armadillo") {
		add(4, behavior.NewRoll(w, m, behavior.DefaultRoll()))
	}
	if is("panda") {
		add(6, behavior.NewLayDown(w, m, behavior.DefaultLayDown()))
		add(5, behavior.NewScared(w, m, behavior.DefaultScared()))
		add(7, behavior.NewSneeze(w, m, behavior.DefaultSneeze()))
	}
	if is("camel") {
		add(6, behavior.NewLayDown(w, m, behavior.DefaultLayDown()))
	}
	if is("frog") {
		add(7, behavior.NewCroak(w, m, behavior.DefaultCroak()))
		add(3, behavior.NewEatMob(w, m, behavior.DefaultEatMob()))
	}
	if is("fox") {
		add(6, behavior.NewNap(w, m, behavior.DefaultNap()))
		add(6, behavior.NewPlay(w, m, behavior.DefaultPlay()))
		add(3, behavior.NewStalkAndPounce(w, m,
			behavior.DefaultStalkAndPounce()))
		add(2, behavior.NewDefendTrusted(w, m,
			behavior.DefaultDefendTrusted()))
		add(4, behavior.NewEatCarriedItem(w, m,
			behavior.EatCarriedItemConfig{}))
	}
	if is("cat", "wolf") {
		add(7, behavior.NewRandomSit(w, m, behavior.DefaultRandomSit()))
	}
	if is("wolf") {
		add(6, behavior.NewBeg(w, m, behavior.DefaultBeg()))
	}
	if is("cat") {
		add(6, behavior.NewPetSleepWithOwner(w, m,
			behavior.DefaultPetSleepWithOwner()))
		add(7, behavior.NewDropItemFor(w, m, behavior.DefaultDropItemFor()))
	}
	if is("axolotl") {
		add(2, behavior.NewPlayDead(w, m, behavior.DefaultPlayDead()))
	}
	if is("llama", "trader_llama") {
		add(5, behavior.NewFollowCaravan(w, m,
			behavior.DefaultFollowCaravan()))
	}
	if is("pillager", "vindicator", "evocation_illager", "illusioner",
		"ravager", "witch") {
		add(5, behavior.NewFollowTargetLeader(w, m,
			behavior.DefaultFollowTargetLeader()))
	}
	if is("zombie", "husk", "drowned", "zombie_villager") && m.snap.Baby {
		add(4, behavior.NewFindMount(w, m, behavior.DefaultFindMount()))
	}
	if cat == "passive" && !is("villager", "wandering_trader") {
		cfg := behavior.DefaultFollowMob()
		cfg.PreferredType = m.kind
		add(6, behavior.NewFollowMob(w, m, cfg))
	}
	if is("villager") {
		add(5, behavior.NewMakeLove(w, m))
		add(5, behavior.NewReceiveLove(w, m))
	}
	// No find_cover assignment: it was given to villagers/
	// traders/piglins/endermen, but its CanUse is simply
	// "under open sky with a covered spot nearby", so a
	// villager in clear daylight spent forever seeking
	// cover and never strolled/worked (probe: FindCover
	// running 300/300 ticks, 0 movement). Rain shelter is
	// move_indoors/hide, which villagers already carry.
	if is("zombie", "husk", "drowned", "zombie_villager", "ravager",
		"silverfish", "endermite") {
		add(5, behavior.NewStompEgg(w, m, behavior.DefaultStompEgg()))
	}

	// ---- target extras ----
	if is("iron_golem") {
		add(1, behavior.NewDefendVillage(w, m,
			behavior.DefaultDefendVillage()))
	}
	if is("ravager") {
		// HoldGround at prio 2 blocked melee (prio 3) forever
		// beyond its 10-block radius: ravager froze at range.
		add(4, behavior.NewHoldGround(w, m, behavior.DefaultHoldGround()))
		add(3, behavior.NewKnockbackRoar(w, m,
			behavior.DefaultKnockbackRoar()))
		add(3, behavior.NewMeleeBox(w, m, behavior.DefaultMeleeBox()))
	}
	if is("wither") {
		add(1, behavior.NewWitherTargetHighestDamage(w, m,
			behavior.DefaultWitherTargetHighestDamage()))
		add(4, behavior.NewWitherRandomAttackPos(w, m,
			behavior.DefaultWitherRandomAttackPos()))
	}
	if is("vex") {
		add(1, behavior.NewVexCopyOwnerTarget(w, m))
		add(6, behavior.NewVexRandomMove(w, m,
			behavior.DefaultVexRandomMove()))
	}
	if is("polar_bear") {
		add(3, behavior.NewStompAttack(w, m, behavior.DefaultStompAttack()))
	}
	if is("ocelot", "cat") {
		add(3, behavior.NewOcelotAttack(w, m,
			behavior.DefaultOcelotAttack()))
	}
	if is("breeze") {
		add(3, behavior.NewJumpAroundTarget(w, m,
			behavior.DefaultJumpAroundTarget()))
	}
	if is("evocation_illager") {
		summon := behavior.DefaultSummonEntity()
		vex := behavior.DefaultSummonChoice()
		vex.Weight = 1
		vex.CooldownTime = 340
		vex.CastDuration = 20
		seq := behavior.DefaultSummonSequence()
		seq.EntityType = "minecraft:vex"
		seq.NumEntitiesSpawned = 3
		seq.Shape = behavior.SummonCircle
		seq.Size = 1.5
		seq.SummonCap = 8
		seq.SummonCapRadius = 16
		vex.Sequence = []behavior.SummonSequence{seq}
		fangs := behavior.DefaultSummonChoice()
		fangs.Weight = 2
		fangs.CooldownTime = 100
		fangs.CastDuration = 20
		fseq := behavior.DefaultSummonSequence()
		fseq.EntityType = "minecraft:evocation_fang"
		fseq.NumEntitiesSpawned = 5
		fseq.Shape = behavior.SummonLine
		fseq.Target = behavior.SummonAtTarget
		fseq.Size = 5
		fangs.Sequence = []behavior.SummonSequence{fseq}
		summon.SummonChoices = []behavior.SummonChoice{vex, fangs}
		add(3, behavior.NewSummonEntity(w, m, summon))

		send := behavior.DefaultSendEvent()
		wololo := behavior.DefaultSendEventChoice()
		wololo.Weight = 1
		wololo.CooldownTime = 140
		wololo.CastDuration = 20
		wololo.Filters = filterKinds("sheep")
		wololo.Sequence = []behavior.SendEventStage{
			{BaseDelay: 20, Event: "minecraft:become_wololo"}}
		send.EventChoices = []behavior.SendEventChoice{wololo}
		add(4, behavior.NewSendEvent(w, m, send))
	}
	if is("illusioner") {
		send := behavior.DefaultSendEvent()
		mirror := behavior.DefaultSendEventChoice()
		mirror.Weight = 1
		mirror.CooldownTime = 200
		mirror.CastDuration = 20
		mirror.Sequence = []behavior.SendEventStage{
			{BaseDelay: 20, Event: "minecraft:mirror"}}
		send.EventChoices = []behavior.SendEventChoice{mirror}
		add(4, behavior.NewSendEvent(w, m, send))
	}
	if is("skeleton_horse") {
		add(2, behavior.NewSkeletonHorseTrap(w, m,
			behavior.DefaultSkeletonHorseTrap()))
	}

	// ---- items ----
	if is("piglin", "fox", "villager", "wandering_trader", "allay",
		"dolphin", "zombie", "husk", "drowned", "skeleton", "stray",
		"bogged", "wither_skeleton", "zombie_villager", "vindicator",
		"pillager", "evocation_illager", "illusioner", "piglin_brute",
		"zombified_piglin") {
		// Hand config: BDS defaults (max_dist 1,
		// goal_radius 0.5) never pass CanUse against
		// node-centre path ends; vanilla species JSON
		// uses a wider search (piglin 8).
		pickup := behavior.DefaultPickupItems()
		pickup.MaxDist = 8
		pickup.SearchHeight = 2
		pickup.GoalRadius = 1.0
		add(4, behavior.NewPickupItems(w, m, pickup))
		add(5, behavior.NewEquipItem(w, m))
	}
	if is("piglin") {
		add(2, behavior.NewAdmireItem(w, m, behavior.DefaultAdmireItem()))
		add(3, behavior.NewBarter(w, m))
		add(6, behavior.NewShareItems(w, m, behavior.DefaultShareItems()))
	}
	if is("fox", "villager") {
		add(6, behavior.NewShareItems(w, m, behavior.DefaultShareItems()))
	}
	if is("pillager", "piglin") {
		add(3, behavior.NewChargeHeldItem(w, m,
			behavior.ChargeHeldItemConfig{Items: []string{"minecraft:arrow"}}))
	}
	if is("panda", "fox") {
		add(6, behavior.NewSnacking(w, m, behavior.DefaultSnacking()))
	}
	if is("wandering_trader") {
		add(3, behavior.NewDrinkMilk(w, m, behavior.DrinkMilkConfig{
			Cooldown: 100,
			Filters: func(self behavior.Mob, o behavior.Actor) bool {
				return w.rain > 0 || !w.day
			}}))
	}
	if is("witch") {
		add(2, behavior.NewDrinkPotion(w, m, behavior.DrinkPotionConfig{
			SpeedModifier: 1,
			Potions: []behavior.Potion{
				{ID: 2, Chance: 1}, {ID: 1, Chance: 1}, {ID: 0, Chance: 1}, {ID: 3, Chance: 1},
			}}))
	}
	if is("allay") {
		add(4, behavior.NewStayNearNoteblock(w, allayMob{m},
			behavior.DefaultStayNearNoteblock()))
		add(3, behavior.NewGiveToNoteblock(w, allayMob{m},
			behavior.DefaultGiveToNoteblock()))
		add(3, behavior.NewGiveToOwner(w, allayMob{m},
			behavior.DefaultGiveToOwner()))
	}
	if is("sheep", "cow", "mooshroom", "goat", "rabbit") {
		add(7, behavior.NewEatBlock(w, m, behavior.DefaultEatBlock()))
	}
	if is("turtle", "frog") {
		cfg := behavior.DefaultLayEgg()
		if kind == "turtle" {
			cfg.TargetBlocks = []string{"minecraft:sand"}
			cfg.EggType = "minecraft:turtle_egg"
		} else {
			cfg.TargetBlocks = []string{"minecraft:water"}
			cfg.EggType = "minecraft:frog_spawn"
		}
		add(4, behavior.NewLayEgg(w, m, cfg))
	}
	if is("enderman") {
		add(7, behavior.NewTakeBlock(w, m, behavior.DefaultTakeBlock()))
		add(7, behavior.NewPlaceBlock(w, m, behavior.DefaultPlaceBlock()))
	}
	if is("silverfish") {
		add(6, behavior.NewSilverfishMerge(w, m))
		add(3, behavior.NewSilverfishWake(w, m))
	}
	if is("bee") {
		// float_tempt is the flying tempt variant.
		if foods, ok := temptFoods[kind]; ok {
			cfg := behavior.DefaultTempt()
			cfg.Tempts = func(player behavior.Actor) bool {
				a, ok := player.(*actor)
				if !ok {
					return false
				}
				for _, f := range foods {
					if shortKind(a.held) == f {
						return true
					}
				}
				return false
			}
			add(4, behavior.NewFloatTempt(w, m, cfg))
		}
	}

	// ---- warden ----
	if is("warden") {
		// Emerge is a spawn component-group goal in vanilla;
		// always-on it re-ran 100 of every 110 ticks and the
		// warden never hunted. Huge cooldown = emerge once
		// per entry, then hunt.
		emerge := behavior.DefaultEmerge()
		emerge.Cooldown = 60000 // uint16-truncated in the goal; 1<<30 became 0
		add(1, behavior.NewEmerge(w, m, emerge))
		add(2, behavior.NewRoar(w, m, behavior.DefaultRoar()))
		add(5, behavior.NewSniff(w, m, behavior.DefaultSniff()))
		add(4, behavior.NewInvestigate(w, m,
			behavior.DefaultInvestigate()))
		add(6, behavior.NewDig(w, m, behavior.DefaultDig()))
	}

	// ---- villager / village ----
	if is("villager", "wandering_trader") {
		for _, poi := range []behavior.POIKind{
			behavior.POIBed, behavior.POIMeetingArea, behavior.POIJobSite} {
			cfg := behavior.DefaultMoveToPOI()
			cfg.POIType = poi
			add(5, behavior.NewMoveToPOI(w, m, cfg))
		}
		add(3, behavior.NewSleep(w, m, behavior.DefaultSleep()))
		add(2, behavior.NewHide(w, m, behavior.DefaultHide()))
		add(6, behavior.NewMingle(w, m, behavior.DefaultMingle()))
		add(6, behavior.NewGoHome(w, m, behavior.DefaultGoHome()))
		add(6, behavior.NewMoveToVillage(w, m,
			behavior.DefaultMoveToVillage()))
		add(7, behavior.NewStrollTowardsVillage(w, m,
			behavior.DefaultStrollTowardsVillage()))
		add(7, behavior.NewMoveThroughVillage(w, m,
			behavior.DefaultMoveThroughVillage()))
		add(7, behavior.NewExploreOutskirts(w, m,
			behavior.DefaultExploreOutskirts()))
		add(4, behavior.NewMoveIndoors(w, m, behavior.DefaultMoveIndoors()))
		add(6, behavior.NewMoveOutdoors(w, m,
			behavior.DefaultMoveOutdoors()))
		add(5, behavior.NewWork(w, m, behavior.DefaultWork()))
		add(2, behavior.NewTradeWithPlayer(w, m,
			behavior.DefaultTradeWithPlayer()))
		// Celebrate removed: raid-end only, froze villagers (see golem note).
		if m.snap.Profession == "farmer" || kind == "villager" {
			add(5, behavior.NewWorkComposter(w, m,
				behavior.DefaultWorkComposter()))
			add(5, behavior.NewHarvestFarmBlock(w, m,
				behavior.DefaultHarvestFarmBlock()))
			add(5, behavior.NewFertilizeFarmBlock(w, m,
				behavior.DefaultFertilizeFarmBlock()))
		}
		if m.snap.Profession == "librarian" {
			add(6, behavior.NewInspectBookshelf(w, m,
				behavior.DefaultInspectBookshelf()))
		}
	}
	if is("iron_golem") {
		add(6, behavior.NewOfferFlower(w, m,
			behavior.DefaultOfferFlower()))
		add(6, behavior.NewMoveThroughVillage(w, m,
			behavior.DefaultMoveThroughVillage()))
		// No always-on Celebrate: it is a raid-end component
		// group goal whose CanUse is always true without a
		// target; at prio 6 with move flags it froze the
		// golem (and villager) for 600 ticks at a time.
	}
	if is("villager") && m.snap.Baby {
		add(6, behavior.NewTakeFlower(w, m, behavior.DefaultTakeFlower()))
		add(6, behavior.NewPlay(w, m, behavior.DefaultPlay()))
	}
	if is("rabbit") {
		add(5, behavior.NewRaidGarden(w, m, behavior.DefaultRaidGarden()))
	}
	// CelebrateSurvive removed for the same reason: its
	// CanUse is unconditionally true (raid-end component
	// group), so villagers/golems/cats set off fireworks
	// forever. No raid-won event travels in the snapshot.
	if is("wandering_trader") {
		add(6, behavior.NewTradeInterest(w, m,
			behavior.DefaultTradeInterest()))
	}

	// ---- ender dragon phase goals ----
	if is("ender_dragon") {
		add(1, behavior.NewDragonDeath(w, dragonMob{m}, behavior.DefaultDragonDeath()))
		add(2, behavior.NewDragonHoldingPattern(w, dragonMob{m},
			behavior.DefaultDragonHoldingPattern()))
		add(3, behavior.NewDragonScanning(w, dragonMob{m},
			behavior.DefaultDragonScanning()))
		add(3, behavior.NewDragonChargePlayer(w, dragonMob{m},
			behavior.DefaultDragonChargePlayer()))
		add(3, behavior.NewDragonStrafePlayer(w, dragonMob{m},
			behavior.DefaultDragonStrafePlayer()))
		add(4, behavior.NewDragonLanding(w, dragonMob{m},
			behavior.DefaultDragonLanding()))
		add(4, behavior.NewDragonFlaming(w, dragonMob{m},
			behavior.DefaultDragonFlaming()))
		add(5, behavior.NewDragonTakeoff(w, dragonMob{m},
			behavior.DefaultDragonTakeoff()))
	}

	_ = strings.Contains // keep strings import if unused above
}
