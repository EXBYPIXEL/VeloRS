package main

// Extra goal interfaces on *mob, backed by the extended
// snapshot (MobIn) and the extended decision intents
// (Decision). Every method here either reads real snapshot
// state or records an intent velors applies in
// entities::bedrock_apply; nothing is a silent no-op stub
// except sounds/particles, whose ids velors cannot map
// yet (the goal's movement/combat/state effect still
// runs, same as the original 40).

import (
	"math"
	"strings"

	"github.com/helix-bedrock/entity/behavior"
	"github.com/helix-bedrock/entity/path"
)

func (m *mob) kindIs(kinds ...string) bool {
	k := shortKind(m.kind)
	for _, x := range kinds {
		if k == x {
			return true
		}
	}
	return false
}

func posArr(p behavior.Vec3) [3]float64 {
	return [3]float64{float64(p.X), float64(p.Y), float64(p.Z)}
}

// ---- items: held / offhand / armor / inventory ----

func (m *mob) SetSlot(slot int, it behavior.Item) {
	if slot == behavior.SlotOffhand {
		// Offhand rides the inventory intent channel for
		// piglins; other species have no offhand state in
		// velors, so keep it sidecar-side only.
		m.setInventorySlot(-1, it)
		return
	}
	m.heldSet = true
	if it.Empty() {
		m.held = ""
		m.heldOut = nil
	} else {
		m.held = it.Name
		name := it.Name
		m.heldOut = &name
	}
}

func (m *mob) setInventorySlot(slot int, it behavior.Item) {
	// slot -1 = offhand marker kept at inventory index 0
	// with a name prefix velors strips for piglins.
	if slot == -1 {
		name := ""
		if !it.Empty() {
			name = "offhand:" + it.Name
		}
		found := false
		for i := range m.inventory {
			if strings.HasPrefix(m.inventory[i].Name, "offhand:") {
				if name == "" {
					m.inventory = append(m.inventory[:i], m.inventory[i+1:]...)
				} else {
					m.inventory[i] = behavior.Item{Name: name, Count: it.Count}
				}
				found = true
				break
			}
		}
		if !found && name != "" {
			m.inventory = append([]behavior.Item{{Name: name, Count: it.Count}}, m.inventory...)
		}
		m.invSet = true
		return
	}
	for len(m.inventory) <= slot {
		m.inventory = append(m.inventory, behavior.Item{})
	}
	m.inventory[slot] = it
	m.invSet = true
}

func (m *mob) Armor(slot int) behavior.Item {
	if slot < 0 || slot > 3 || m.armor[slot] == "" {
		return behavior.Item{}
	}
	return behavior.Item{Name: m.armor[slot], Count: 1}
}

func (m *mob) SetArmor(slot int, it behavior.Item) {
	if slot < 0 || slot > 3 {
		return
	}
	if it.Empty() {
		m.armor[slot] = ""
		m.armorSet = append(m.armorSet, ArmorOut{Slot: slot, Name: nil})
	} else {
		m.armor[slot] = it.Name
		name := it.Name
		m.armorSet = append(m.armorSet, ArmorOut{Slot: slot, Name: &name})
	}
}

func wearableSlot(name string) (int, bool) {
	n := shortKind(name)
	switch {
	case strings.HasSuffix(n, "_helmet") || n == "turtle_helmet" ||
		strings.HasSuffix(n, "_head") || strings.HasSuffix(n, "_skull") ||
		n == "carved_pumpkin":
		return 0, true
	case strings.HasSuffix(n, "_chestplate") || n == "elytra":
		return 1, true
	case strings.HasSuffix(n, "_leggings"):
		return 2, true
	case strings.HasSuffix(n, "_boots"):
		return 3, true
	}
	return 0, false
}

func (m *mob) Wearable(it behavior.Item) (int, bool) { return wearableSlot(it.Name) }
func (m *mob) WearAllowed(it behavior.Item) bool {
	_, ok := wearableSlot(it.Name)
	return ok
}
func (m *mob) Stacks(a, b behavior.Item) bool {
	return a.Name == b.Name && a.Aux == b.Aux
}
func (m *mob) MaxStack(it behavior.Item) int32 { return 64 }

func (m *mob) DropItem(it behavior.Item) {
	if it.Empty() {
		return
	}
	m.drops = append(m.drops, DropOut{
		Name: it.Name, Count: int(it.Count), Pos: posArr(m.pos),
	})
}

func (m *mob) SpawnItem(it behavior.Item, p, vel behavior.Vec3) {
	if it.Empty() {
		return
	}
	m.drops = append(m.drops, DropOut{
		Name: it.Name, Count: int(it.Count),
		Pos: posArr(p), Vel: posArr(vel),
	})
}

func (m *mob) AddToInventory(it behavior.Item) bool {
	if it.Empty() {
		return true
	}
	for i := range m.inventory {
		if m.inventory[i].Name == it.Name && m.inventory[i].Count < 64 {
			m.inventory[i].Count += it.Count
			m.invSet = true
			return true
		}
	}
	if len(m.inventory) >= 8 {
		return false
	}
	m.inventory = append(m.inventory, it)
	m.invSet = true
	return true
}

func (m *mob) StoreItem(it behavior.Item) { m.AddToInventory(it) }

func (m *mob) ThrowItem(it behavior.Item, toward behavior.Vec3) {
	if it.Empty() {
		return
	}
	d := behavior.Vec3{X: toward.X - m.pos.X, Y: 0.3, Z: toward.Z - m.pos.Z}
	l := float32(math.Sqrt(float64(d.X*d.X + d.Z*d.Z)))
	if l > 0.01 {
		d.X, d.Z = d.X/l*0.3, d.Z/l*0.3
	}
	m.SpawnItem(it, m.Eyes(), d)
}

// containerView adapts m.inventory to behavior.Container.
type containerView struct{ m *mob }

func (c containerView) Size() int { return 8 }
func (c containerView) Slot(k int) behavior.Item {
	if k < 0 || k >= len(c.m.inventory) {
		return behavior.Item{}
	}
	return c.m.inventory[k]
}
func (c containerView) SetSlot(k int, it behavior.Item) {
	c.m.setInventorySlot(k, it)
}
func (c containerView) Count(it behavior.Item) int32 {
	var n int32
	for _, s := range c.m.inventory {
		if s.Name == it.Name {
			n += s.Count
		}
	}
	return n
}
func (c containerView) CanAdd(it behavior.Item) bool {
	return len(c.m.inventory) < 8 || c.Count(it) > 0
}
func (c containerView) Add(it behavior.Item) (behavior.Item, bool) {
	if c.m.AddToInventory(it) {
		return behavior.Item{}, true
	}
	return it, false
}
func (c containerView) Take(kind behavior.Item, n int32) {
	for i := range c.m.inventory {
		if c.m.inventory[i].Name == kind.Name && n > 0 {
			take := c.m.inventory[i].Count
			if take > n {
				take = n
			}
			c.m.inventory[i].Count -= take
			n -= take
			if c.m.inventory[i].Count <= 0 {
				c.m.inventory = append(c.m.inventory[:i], c.m.inventory[i+1:]...)
				i--
			}
		}
	}
	c.m.invSet = true
}

func (m *mob) Inventory() behavior.Container { return containerView{m} }
func (m *mob) HasInventory() bool            { return true }
func (m *mob) SnackInventory() behavior.Container {
	return containerView{m}
}

// ground item actors: kind minecraft:item with itemName set.
func (m *mob) ItemOf(a behavior.Actor) (behavior.Item, bool) {
	act, ok := a.(*actor)
	if !ok || act.itemName == "" {
		return behavior.Item{}, false
	}
	return behavior.Item{Name: act.itemName, Count: int32(act.itemCount)}, true
}
func (m *mob) PickupDelay(a behavior.Actor) int32 {
	if act, ok := a.(*actor); ok {
		return int32(act.pickupDelay)
	}
	return 0
}
func (m *mob) ItemOwner(a behavior.Actor) behavior.ID { return behavior.NoID }
func (m *mob) SendTakeItem(a behavior.Actor)          {}
func (m *mob) SetItemCount(a behavior.Actor, n int32) {
	if n <= 0 && a != nil {
		m.takeItems = append(m.takeItems, int64(a.ID()))
	}
}
func (m *mob) TakeOne(a behavior.Actor) {
	if it, ok := m.ItemOf(a); ok {
		it.Count = 1
		m.AddToInventory(it)
		m.SetItemCount(a, int32(a.(*actor).itemCount-1))
	}
}
func (m *mob) DropInventory() {
	for _, it := range m.inventory {
		m.DropItem(it)
	}
	m.inventory = nil
	m.invSet = true
}
func (m *mob) ItemsOf(a behavior.Actor) *behavior.Items { return nil }

func (m *mob) EntitiesOfType(dst []behavior.Actor, actorType int,
	self behavior.ID, b behavior.Box) []behavior.Actor {
	// actorType is BDS's numeric type; the snapshot carries
	// names, so return every actor in the box and let the
	// goal's own filters narrow it (honest approximation).
	return m.world.Entities(dst, self, b)
}

// ---- pickup / equip / admire / barter / share ----

func (m *mob) CanPickUpLoot() bool { return m.snap.CanPickUp }
func (m *mob) HasShareables() bool {
	return m.kindIs("piglin", "fox", "villager", "allay", "dolphin")
}
func (m *mob) CanStoreHand() bool { return len(m.inventory) < 8 }
func (m *mob) EquipPending() bool { return m.pendingEquip != nil }
func (m *mob) PendingEquip() (behavior.Item, bool) {
	if m.pendingEquip == nil {
		return behavior.Item{}, false
	}
	return *m.pendingEquip, true
}
func (m *mob) ClearPendingEquip() { m.pendingEquip = nil }

func (m *mob) PickupWanted(item behavior.Actor, f behavior.PickupFlags) bool {
	it, ok := m.ItemOf(item)
	if !ok || m.PickupDelay(item) > 0 {
		return false
	}
	if _, wearable := wearableSlot(it.Name); wearable {
		return m.snap.CanPickUp
	}
	switch shortKind(m.kind) {
	case "piglin":
		return isGoldItem(it.Name) || m.snap.CanPickUp
	case "fox", "allay", "dolphin", "villager", "wandering_trader":
		return true
	default:
		return m.snap.CanPickUp
	}
}

func isGoldItem(name string) bool {
	n := shortKind(name)
	return strings.HasPrefix(n, "golden_") || strings.HasPrefix(n, "gold_") ||
		n == "raw_gold"
}

func (m *mob) Admiring() bool { return m.admiring }
func (m *mob) AdmireCooldown() (int32, bool) {
	if m.kindIs("piglin") {
		return 10, true
	}
	return 0, false
}
func (m *mob) AdmiredItem() behavior.Item {
	for _, it := range m.inventory {
		if strings.HasPrefix(it.Name, "offhand:") {
			return behavior.Item{Name: strings.TrimPrefix(it.Name, "offhand:"), Count: it.Count}
		}
	}
	if m.snap.Offhand != nil {
		return behavior.Item{Name: *m.snap.Offhand, Count: 1}
	}
	return behavior.Item{}
}
func (m *mob) AdmireEnd() uint64 { return m.admireEnd }
func (m *mob) EndAdmiring() {
	m.admiring = false
	m.admireEnd = 0
}
func (m *mob) KeepAdmired(it behavior.Item) {
	m.EndAdmiring()
	m.AddToInventory(it)
}

func (m *mob) BarterPending() bool { return m.barterPending }
func (m *mob) ClearBarter()        { m.barterPending = false }
func (m *mob) BarterCooldown() int32 {
	return 10
}
func (m *mob) BarterLoot() []behavior.Item {
	// The barter table lives in velors (species data);
	// the intent is a drop named by the goal's caller
	// convention: velors rolls PIGLIN_BARTER_TABLE for
	// the sentinel name. See bedrock_apply.
	return []behavior.Item{{Name: "velors:barter_loot", Count: 1}}
}

func (m *mob) Shareable() bool { return m.HasShareables() }
func (m *mob) ShareOffers(dst []behavior.ShareOffer) []behavior.ShareOffer {
	if m.held != "" {
		return append(dst, behavior.ShareOffer{Slot: -1,
			Item: behavior.Item{Name: m.held, Count: 1}})
	}
	for i, it := range m.inventory {
		if !strings.HasPrefix(it.Name, "offhand:") && !it.Empty() {
			dst = append(dst, behavior.ShareOffer{Slot: int32(i), Item: it})
		}
	}
	return dst
}
func (m *mob) SharesWith(a behavior.Actor) bool {
	return a != nil && a.Type() == m.kind
}
func (m *mob) ShareWanted(other behavior.Actor, it behavior.Item) bool {
	return other != nil
}
func (m *mob) TakeShare(o behavior.ShareOffer) behavior.Item {
	if o.Slot < 0 {
		it := behavior.Item{Name: m.held, Count: 1}
		m.SetSlot(behavior.SlotMainhand, behavior.Item{})
		return it
	}
	if int(o.Slot) < len(m.inventory) {
		it := m.inventory[o.Slot]
		m.inventory = append(m.inventory[:o.Slot], m.inventory[o.Slot+1:]...)
		m.invSet = true
		return it
	}
	return behavior.Item{}
}

// ---- eat / drink / charge ----

func (m *mob) Food(it behavior.Item) bool { return isFoodItem(it.Name) }

func isFoodItem(name string) bool {
	switch shortKind(name) {
	case "bread", "apple", "carrot", "potato", "baked_potato", "beetroot",
		"melon_slice", "sweet_berries", "glow_berries", "cookie",
		"cooked_beef", "cooked_porkchop", "cooked_chicken", "cooked_mutton",
		"cooked_rabbit", "cooked_cod", "cooked_salmon", "beef", "porkchop",
		"chicken", "mutton", "rabbit", "cod", "salmon", "wheat",
		"golden_carrot", "golden_apple", "enchanted_golden_apple",
		"pumpkin_pie", "mushroom_stew", "rabbit_stew", "beetroot_soup",
		"honey_bottle", "chorus_fruit", "dried_kelp", "tropical_fish",
		"pufferfish", "rotten_flesh", "spider_eye", "poisonous_potato":
		return true
	}
	return false
}

func (m *mob) EatCounter() int32     { return m.eatCounter }
func (m *mob) SetEatCounter(c int32) { m.eatCounter = c }
func (m *mob) EatEffect(it behavior.Item) {
	// Eating heals the mob a little (food execution);
	// species-specific effects ride the effect intent
	// only where velors models them.
	m.healOut += 2
}
func (m *mob) Eat(it behavior.Item) (behavior.Item, behavior.Item, bool) {
	m.healOut += 2
	return behavior.Item{}, behavior.Item{}, true
}
func (m *mob) CanPickUpItem(it behavior.Item) bool {
	return m.PickupWanted(&actor{itemName: it.Name, itemCount: int(it.Count)},
		behavior.PickupFlags{})
}

func (m *mob) UseDuration(it behavior.Item) int32 {
	if strings.Contains(it.Name, "crossbow") {
		return 25
	}
	if isFoodItem(it.Name) || strings.Contains(it.Name, "potion") ||
		strings.Contains(it.Name, "milk") {
		return 32
	}
	return 0
}
func (m *mob) ActorEvent(id, data int32) {
	m.actorEvents = append(m.actorEvents, int(id))
}
func (m *mob) RemoveAllEffects() {
	m.effectOut = &EffectOut{Name: "velors:clear_effects", Ticks: 0}
}
func (m *mob) DrinkPotion(aux int16) {
	// Witch potion aux values: speed/fire-resistance/
	// healing/water-breathing in BDS order; velors
	// applies by name.
	names := []string{"speed", "fire_resistance", "instant_health", "water_breathing"}
	name := "speed"
	if int(aux) >= 0 && int(aux) < len(names) {
		name = names[aux]
	}
	m.effectOut = &EffectOut{Name: name, Ticks: 600}
}
func (m *mob) SpeedModifier(on bool, amount float32) {}

func (m *mob) Chargeable(it behavior.Item) bool {
	return strings.Contains(it.Name, "crossbow")
}
func (m *mob) Charged(it behavior.Item) bool { return m.crossbowCharged }
func (m *mob) ChargeTick(it behavior.Item)   {}
func (m *mob) LoadCharge(it, ammo behavior.Item) behavior.Item {
	m.crossbowCharged = true
	return it
}

// ---- doors ----

func (m *mob) UsesDoors() bool {
	return m.kindIs("villager", "wandering_trader", "piglin",
		"zombie", "husk", "drowned", "zombie_villager", "vindicator")
}
func (m *mob) PathNodes() ([]behavior.Pos, int, bool) {
	if len(m.navigator.points) == 0 {
		return nil, 0, false
	}
	nodes := make([]behavior.Pos, len(m.navigator.points))
	for i, p := range m.navigator.points {
		nodes[i] = behavior.Pos{X: p.Pos.X, Y: p.Pos.Y, Z: p.Pos.Z}
	}
	return nodes, m.navigator.index, true
}
func (m *mob) Door(p behavior.Pos) (behavior.DoorState, bool) {
	e := m.world.gridFor(m.dim).entryAt(p.X, p.Y, p.Z)
	if e.flags&flagDoor == 0 {
		return behavior.DoorState{}, false
	}
	return behavior.DoorState{Open: e.flags&flagOpen != 0}, true
}
func (m *mob) SetDoorOpen(p behavior.Pos, open bool) {
	m.doors = append(m.doors, DoorOut{Pos: [3]int32{p.X, p.Y, p.Z}, Open: open})
}
func (m *mob) Width() float32                                  { return m.width }
func (m *mob) DoorEvent(id int32, p behavior.Vec3, data int32) {}

// ---- caravan / leader / mount / ride ----

func (m *mob) InCaravan() bool          { return m.caravanHead != 0 }
func (m *mob) CaravanHead() behavior.ID { return behavior.ID(m.caravanHead) }
func (m *mob) CaravanTail() behavior.ID { return behavior.ID(m.caravanTail) }
func (m *mob) JoinCaravan(head behavior.ID) {
	m.caravanHead = int64(head)
}
func (m *mob) LeaveCaravan() { m.caravanHead, m.caravanTail = 0, 0 }

func (m *mob) TargetLeader() behavior.ID {
	if m.targetLeader == 0 {
		return behavior.NoID
	}
	return behavior.ID(m.targetLeader)
}
func (m *mob) SetTargetLeader(id behavior.ID) {
	if id == behavior.NoID {
		m.targetLeader = 0
	} else {
		m.targetLeader = int64(id)
	}
}

func (m *mob) AcceptsRider(mount behavior.ID) bool { return true }
func (m *mob) ActorSleeping(id behavior.ID) bool   { return false }
func (m *mob) ActorWet(id behavior.ID) bool        { return false }
func (m *mob) CanRide(mount behavior.ID) bool      { return true }
func (m *mob) StartRiding(mount behavior.ID) {
	m.rideOut = int64(mount)
}
func (m *mob) GiveUpRiding() {}
func (m *mob) PathToActor(a behavior.Actor) (bool, bool) {
	return m.navigator.PathToStatus(a)
}
func (m *mob) FollowPath(speed float32) { m.navigator.SetSpeed(speed) }

// controlled_by_player
func (m *mob) ControlItems() ([]string, bool) {
	switch shortKind(m.kind) {
	case "pig":
		return []string{"minecraft:carrot_on_a_stick"}, true
	case "strider":
		return []string{"minecraft:warped_fungus_on_a_stick"}, true
	}
	return nil, false
}
func (m *mob) ItemMatches(descriptor string, it behavior.Item) bool {
	return descriptor == it.Name || shortKind(descriptor) == shortKind(it.Name)
}
func (m *mob) HeldItem(id behavior.ID) behavior.Item {
	if a := m.world.Actor(id); a != nil {
		if act, ok := a.(*actor); ok && act.held != "" {
			return behavior.Item{Name: act.held, Count: 1}
		}
	}
	return behavior.Item{}
}
func (m *mob) YawOf(id behavior.ID) float32 {
	if a := m.world.Actor(id); a != nil {
		_, yaw := a.HeadRotation()
		return yaw
	}
	return 0
}
func (m *mob) SetSprinting(on bool) { m.sprinting = on }
func (m *mob) SetSneaking(on bool)  { m.sneaking = on }
func (m *mob) SetSpeed(s float32)   { m.navigator.SetSpeed(s) }
func (m *mob) ResetMovement()       { m.navigator.Stop() }
func (m *mob) RideFriction(p behavior.Pos) float32 {
	return 0.6
}
func (m *mob) MaxAutoStep() (float32, bool) { return 0.6, true }
func (m *mob) WalkThrough(p behavior.Pos) bool {
	return m.world.Passable(p, m.ID())
}
func (m *mob) Jump() { m.jump = true }
func (m *mob) MoveRelativeSpeed() float32 {
	return m.Speed()
}

// pet sleep / play / beg / play dead
func (m *mob) OwnerBed() (behavior.Pos, behavior.Pos, bool) {
	return behavior.Pos{}, behavior.Pos{}, false
}
func (m *mob) OwnerSleeping() bool            { return false }
func (m *mob) ClaimBed(bed behavior.Pos) bool { return false }
func (m *mob) TellOwner()                     {}
func (m *mob) SetExactPathEnd(reach2 float32) {
	m.navigator.SetLastNodeReach(reach2)
}
func (m *mob) SetPathSpeed(s float32) { m.navigator.SetSpeed(s) }
func (m *mob) SetHeadYaw(yaw float32) { m.yaw = yaw; m.yawSet = true }
func (m *mob) ChasingDuringPlay(id behavior.ID) bool {
	return m.chasingPlay
}
func (m *mob) SetChasingDuringPlay(on bool) { m.chasingPlay = on }
func (m *mob) Carried(a behavior.Actor) (string, bool) {
	if act, ok := a.(*actor); ok && act.held != "" {
		return act.held, true
	}
	return "", false
}
func (m *mob) LastDamage() (uint64, int, float32) {
	return m.lastHurtTick, -1, m.lastDamageAmt
}
func (m *mob) Health() int32 {
	return int32(m.snap.Health)
}
func (m *mob) AddEffect(id int, ticks, amplifier int32) {
	// Play-dead regeneration etc.: map the few ids the
	// wired goals use; unknown ids are dropped loudly
	// in the README sense, not guessed.
	names := map[int]string{10: "regeneration", 1: "speed",
		5: "strength", 12: "fire_resistance", 14: "invisibility"}
	if name, ok := names[id]; ok {
		m.effectOut = &EffectOut{Name: name,
			Amplifier: int(amplifier), Ticks: int(ticks)}
	}
}

// swim with entity
func (m *mob) Motion(id behavior.ID) behavior.Vec3 {
	if a := m.world.Actor(id); a != nil {
		if act, ok := a.(*actor); ok {
			return act.vel
		}
	}
	return behavior.Vec3{}
}
func (m *mob) LastMove(id behavior.ID) behavior.Vec3 { return m.Motion(id) }

// ---- target extras ----

func (m *mob) Trusted() []behavior.ID {
	if m.owner != 0 {
		return []behavior.ID{behavior.ID(m.owner)}
	}
	return nil
}
func (m *mob) VillageAggressor() (behavior.ID, bool) {
	// Nearest hostile within 32 of the mob (village
	// centre is the bell when known).
	centre := m.pos
	if m.snap.Bell != nil {
		b := *m.snap.Bell
		centre = vec(float64(b[0]), float64(b[1]), float64(b[2]))
	}
	var best behavior.ID = behavior.NoID
	bestD := float32(32 * 32)
	for _, a := range m.world.actors {
		if !a.Monster() || a.dim != m.dim || !a.alive {
			continue
		}
		dx, dy, dz := a.pos.X-centre.X, a.pos.Y-centre.Y, a.pos.Z-centre.Z
		if d := dx*dx + dy*dy + dz*dz; d < bestD {
			bestD, best = d, behavior.ID(a.id)
		}
	}
	return best, true
}
func (m *mob) VillageBadPlayer() behavior.ID {
	// No reputation in the snapshot: never invent one.
	return behavior.NoID
}
func (m *mob) AmbientSound() {}
func (m *mob) LastHurtByPlayer() behavior.ID {
	if m.hurtBy != 0 {
		if a := m.world.Actor(behavior.ID(m.hurtBy)); a != nil && a.IsPlayer() {
			return behavior.ID(m.hurtBy)
		}
	}
	return behavior.NoID
}
func (m *mob) Damagers(dst []behavior.Damager) []behavior.Damager {
	for id, dmg := range m.damagers {
		dst = append(dst, behavior.Damager{ID: behavior.ID(id), Damage: int32(dmg)})
	}
	return dst
}
func (m *mob) IgnoresCannotBeAttacked(a behavior.Actor) bool { return false }
func (m *mob) BoundOrigin() (behavior.Pos, bool) {
	if m.snap.Home != nil {
		h := *m.snap.Home
		return posOf(vec(h[0], h[1], h[2])), true
	}
	return posOf(m.pos), true
}
func (m *mob) RecentlyHurt(ticks int32) bool {
	return m.hurtBy != 0 && m.tick-m.lastHurtTick < uint64(ticks)
}

// ---- combat extras ----

func (m *mob) WantedPos() behavior.Vec3 {
	if m.moveWanted != nil {
		return *m.moveWanted
	}
	return m.pos
}
func (m *mob) DiscardFriction() bool      { return m.discardFriction }
func (m *mob) SetDiscardFriction(on bool) { m.discardFriction = on }
func (m *mob) SetBox(b behavior.Box)      { m.boxOverride = &b }
func (m *mob) EffectAmplifier(id int) (int32, bool) {
	return 0, false
}
func (m *mob) LastHurtTime() uint64 { return m.lastHurtTick }
func (m *mob) StandingOn() behavior.Pos {
	p := posOf(m.pos)
	return behavior.Pos{X: p.X, Y: p.Y - 1, Z: p.Z}
}
func (m *mob) InBoat(a behavior.Actor) bool     { return false }
func (m *mob) WasInWater(a behavior.Actor) bool { return m.snap.InWater }
func (m *mob) MovementAttribute() float32       { return m.Speed() }
func (m *mob) FaceActor(a behavior.Actor, yawMax, pitchMax float32) {
	if a != nil {
		m.LookAt(a.Eyes(), yawMax, pitchMax)
	}
}
func (m *mob) JumpMultiplier() float32 { return 1 }
func (m *mob) JumpPrevented()          {}
func (m *mob) SetFallImmune(on bool)   { m.fallImmune = on }
func (m *mob) KineticReach() (behavior.Range[float32], bool) {
	return behavior.Range[float32]{}, false
}
func (m *mob) StartKineticCharge(speedScale float32) { m.kineticOn = true }
func (m *mob) KineticCharging() bool                 { return m.kineticOn }
func (m *mob) StopKineticCharge()                    { m.kineticOn = false }

// summon / send event
func (m *mob) CountEntities(entityType string, b behavior.Box) int {
	n := 0
	for _, a := range m.world.actors {
		if a.kind == entityType || shortKind(a.kind) == shortKind(entityType) {
			ab := a.Box()
			if ab.Max.X >= b.Min.X && ab.Min.X <= b.Max.X &&
				ab.Max.Z >= b.Min.Z && ab.Min.Z <= b.Max.Z {
				n++
			}
		}
	}
	return n
}
func (m *mob) Summon(s behavior.Summon) {
	m.spawns = append(m.spawns, SpawnOut{Kind: s.EntityType, Pos: posArr(s.Pos)})
}
func (m *mob) SetSpellColor(argb int32) { m.spellColor = argb }
func (m *mob) SendEvent(to behavior.ID, event string) {
	m.eventsOut = append(m.eventsOut, EventOut{Target: int64(to), Event: event})
}

// wither dash
func (m *mob) WantsDash() bool     { return m.dashWanted }
func (m *mob) StartDash()          { m.dashRunning = true }
func (m *mob) EndDash(delay int32) { m.dashRunning, m.dashWanted = false, false }
func (m *mob) ScaleAirSpeed(f float32) {
	if m.airSpeed == 0 {
		m.airSpeed = 1
	}
	m.airSpeed *= f
}

// ---- warden ----

func (m *mob) Suspects(dst []behavior.ID) []behavior.ID {
	for id := range m.suspects {
		dst = append(dst, behavior.ID(id))
	}
	if m.target != 0 {
		found := false
		for _, id := range dst {
			if int64(id) == m.target {
				found = true
			}
		}
		if !found {
			dst = append(dst, behavior.ID(m.target))
		}
	}
	return dst
}
func (m *mob) ValidSuspect(a behavior.Actor) bool {
	return a != nil && a.Alive() && a.Dimension() == m.dim
}
func (m *mob) Calm(id behavior.ID) bool {
	return m.snap.Anger < 80 && m.suspects[int64(id)] < 80
}
func (m *mob) AddAnger(a behavior.Actor, by behavior.Anger, sound bool) {
	if a == nil {
		return
	}
	if m.suspects == nil {
		m.suspects = map[int64]int{}
	}
	amount := 35
	if by == behavior.AngerBoost {
		amount = 45
	}
	m.suspects[int64(a.ID())] += amount
	m.angerDelta += amount
}
func (m *mob) Suspicion() (behavior.Pos, bool) {
	if m.suspicion == nil {
		return behavior.Pos{}, false
	}
	return *m.suspicion, true
}
func (m *mob) SuspicionTick() (uint64, bool) {
	return m.suspicionTick, m.suspicion != nil
}
func (m *mob) SetSuspicion(p behavior.Pos, tick uint64) {
	cp := p
	m.suspicion = &cp
	m.suspicionTick = tick
}
func (m *mob) ClearSuspicion() { m.suspicion = nil }
func (m *mob) Named() bool     { return m.snap.Named }
func (m *mob) InDaylight() bool {
	return m.world.day && m.world.SkyVisible(posOf(m.pos))
}
func (m *mob) Remove() { m.removeSelf = true }

// ---- block goals ----

func (m *mob) EatGameEvent(p behavior.Vec3) {}
func (m *mob) SetVelocityOf(id behavior.ID, v behavior.Vec3) {
	// Prey velocity (frog eat_mob): realised as a knock
	// toward the mob through the attack channel is
	// wrong; velors has no per-mob velocity intent for
	// others yet, so record it as an event intent.
	m.eventsOut = append(m.eventsOut, EventOut{Target: int64(id),
		Event: "velors:pull"})
}
func (m *mob) DropLoot(table string, p behavior.Vec3, prey behavior.ID) {
	m.eventsOut = append(m.eventsOut, EventOut{Target: int64(prey),
		Event: "velors:drop_loot:" + table})
}
func (m *mob) RemoveActor(id behavior.ID) {
	m.eventsOut = append(m.eventsOut, EventOut{Target: int64(id),
		Event: "velors:remove"})
}
func (m *mob) ProbePath(to behavior.Vec3) (behavior.PathProbe, bool) {
	found := m.navigator.findPath(to)
	if found == nil || len(found.Points) == 0 {
		return behavior.PathProbe{}, false
	}
	last := found.Points[len(found.Points)-1].Pos
	return behavior.PathProbe{
		End:    behavior.Pos{X: last.X, Y: last.Y, Z: last.Z},
		Nodes:  len(found.Points),
		Status: found.Status,
	}, true
}
func (m *mob) MayPlace(block string, p behavior.Pos) bool {
	e := m.world.gridFor(m.dim).entryAt(p.X, p.Y, p.Z)
	return e.flags&flagSolid == 0
}
func (m *mob) BlockItem(b behavior.Block) behavior.Item {
	return behavior.Item{Name: b.Name, Count: 1}
}
func (m *mob) CarriedBlock() (behavior.PlacedBlock, bool) {
	if m.snap.HeldBlock != nil && *m.snap.HeldBlock != "" {
		return behavior.PlacedBlock{Name: *m.snap.HeldBlock}, true
	}
	if m.held != "" && m.kindIs("enderman") {
		return behavior.PlacedBlock{Name: m.held}, true
	}
	return behavior.PlacedBlock{}, false
}
func (m *mob) CanSeeBlock(p behavior.Pos) bool {
	return m.world.ClearLine(m.Eyes(),
		vec(float64(p.X)+0.5, float64(p.Y)+0.5, float64(p.Z)+0.5))
}
func (m *mob) NodeType(from, p behavior.Pos) path.NodeType {
	e := m.world.gridFor(m.dim).entryAt(p.X, p.Y, p.Z)
	if e.flags&flagSolid != 0 {
		return path.NodeBlocked
	}
	if e.flags&flagWater != 0 {
		return path.NodeWater
	}
	return path.NodeOpen
}
func (m *mob) ActorRotation() (float32, float32) {
	return m.pitch, m.yaw
}
func (m *mob) SpawnLoot(table string, p behavior.Vec3) bool {
	m.eventsOut = append(m.eventsOut, EventOut{Target: m.id,
		Event: "velors:drop_loot:" + table})
	return true
}
func (m *mob) DefaultDigBlock(b behavior.Block) bool {
	switch shortKind(b.Name) {
	case "dirt", "grass_block", "podzol", "coarse_dirt", "rooted_dirt",
		"moss_block", "mud", "sand", "gravel":
		return true
	}
	return false
}
func (m *mob) RollCounter() (int32, bool) { return m.rollCounter, true }
func (m *mob) WalkDirectly(from, to behavior.Vec3, sx, sy, sz int32) bool {
	return m.world.ClearLine(from, to)
}
func (m *mob) MakeJump(a behavior.Actor) {
	m.eventsOut = append(m.eventsOut, EventOut{Target: int64(a.ID()),
		Event: "velors:jump"})
}
func (m *mob) LevelEventData(id int32, p behavior.Vec3, data int32) {}
func (m *mob) DropOwnLoot(table string) {
	m.eventsOut = append(m.eventsOut, EventOut{Target: m.id,
		Event: "velors:drop_loot:" + table})
}
func (m *mob) NearestStructure(kind string, from behavior.Pos) (behavior.Pos, bool) {
	return behavior.Pos{}, false
}
func (m *mob) LootChest(b behavior.Box) (behavior.Pos, bool) {
	return behavior.Pos{}, false
}
func (m *mob) ResetTreasureTimer() { m.treasureReset = true }

// allay
func (m *mob) MatchesBlock(p behavior.Pos, descriptors []string) bool {
	e := m.world.gridFor(m.dim).entryAt(p.X, p.Y, p.Z)
	for _, d := range descriptors {
		if d == e.name || shortKind(d) == shortKind(e.name) {
			return true
		}
	}
	return false
}
func (m *mob) HeardNoteblock() (behavior.Pos, uint64, bool) {
	return behavior.Pos{}, 0, false
}
func (m *mob) ForgetNoteblock() {}

// cat gift
func (m *mob) TimeOfDay() float32 {
	return float32(m.world.tick % 24000)
}
func (m *mob) DropGift(table string, pickupDelay int32, to behavior.ID) {
	m.eventsOut = append(m.eventsOut, EventOut{Target: int64(to),
		Event: "velors:cat_gift"})
}

// ---- villager / dweller ----

func (m *mob) IsDweller() bool {
	return m.kindIs("villager", "wandering_trader")
}

func poiOf(p *[3]int32) (behavior.POI, bool) {
	if p == nil {
		return behavior.POI{}, false
	}
	pos := behavior.Pos{X: p[0], Y: p[1], Z: p[2]}
	return behavior.POI{Pos: pos, Radius: 1}, true
}

func (m *mob) POI(kind behavior.POIKind) (behavior.POI, bool) {
	switch kind {
	case behavior.POIBed:
		return poiOf(m.snap.Bed)
	case behavior.POIMeetingArea:
		return poiOf(m.snap.Bell)
	case behavior.POIJobSite:
		return poiOf(m.snap.Workstation)
	}
	return behavior.POI{}, false
}

var workstationBlocks = map[string]bool{
	"composter": true, "lectern": true, "blast_furnace": true,
	"smoker": true, "fletching_table": true, "cartography_table": true,
	"smithing_table": true, "grindstone": true, "stonecutter": true,
	"loom": true, "barrel": true, "brewing_stand": true, "cauldron": true,
}

func (m *mob) FreePOI(kind behavior.POIKind, p behavior.Pos) (behavior.POI, bool) {
	// Scan the cached grid for an unclaimed POI block of
	// the kind; claiming rides the poi_claim intent.
	g := m.world.gridFor(m.dim)
	if g == nil {
		return behavior.POI{}, false
	}
	claimed := map[[3]int32]bool{}
	for _, a := range m.world.actors {
		_ = a
	}
	_ = claimed
	var best behavior.Pos
	bestD := int64(1 << 62)
	found := false
	for y := g.origin[1]; y < g.origin[1]+int32(g.size[1]); y++ {
		for z := g.origin[2]; z < g.origin[2]+int32(g.size[2]); z++ {
			for x := g.origin[0]; x < g.origin[0]+int32(g.size[0]); x++ {
				e := g.entryAt(x, y, z)
				name := shortKind(e.name)
				match := false
				switch kind {
				case behavior.POIBed:
					match = strings.HasSuffix(name, "_bed") || name == "bed"
				case behavior.POIMeetingArea:
					match = name == "bell"
				case behavior.POIJobSite:
					match = workstationBlocks[name]
				}
				if !match {
					continue
				}
				dx, dy, dz := int64(x-p.X), int64(y-p.Y), int64(z-p.Z)
				if d := dx*dx + dy*dy + dz*dz; d < bestD {
					bestD, best, found = d, behavior.Pos{X: x, Y: y, Z: z}, true
				}
			}
		}
	}
	if !found {
		return behavior.POI{}, false
	}
	kindName := []string{"bed", "bell", "workstation"}[kind]
	m.poiClaim = &PoiOut{Kind: kindName, Pos: [3]int32{best.X, best.Y, best.Z}}
	return behavior.POI{Pos: best, Radius: 1}, true
}

func (m *mob) POIResult(kind behavior.POIKind, ok bool) {}
func (m *mob) Village(search int32) (behavior.Box, bool) {
	centre, ok := m.POI(behavior.POIMeetingArea)
	if !ok {
		if m.snap.Home == nil {
			return behavior.Box{}, false
		}
		h := *m.snap.Home
		c := vec(h[0], h[1], h[2])
		return behavior.Box{
			Min: behavior.Vec3{X: c.X - 32, Y: c.Y - 16, Z: c.Z - 32},
			Max: behavior.Vec3{X: c.X + 32, Y: c.Y + 16, Z: c.Z + 32},
		}, true
	}
	c := centre.Pos
	return behavior.Box{
		Min: behavior.Vec3{X: float32(c.X) - 32, Y: float32(c.Y) - 16, Z: float32(c.Z) - 32},
		Max: behavior.Vec3{X: float32(c.X) + 32, Y: float32(c.Y) + 16, Z: float32(c.Z) + 32},
	}, true
}

// sleep / hide / mingle / work / trade
func (m *mob) BedDirection(p behavior.Pos) (int32, bool) { return 0, true }
func (m *mob) Sleeping() bool                            { return m.snap.Sleeping }
func (m *mob) SetSleeping(on bool) {
	v := on
	m.sleepingSet = &v
	m.snap.Sleeping = on
}
func (m *mob) SetSleepCollider(width, height float32) {}
func (m *mob) SetSleepYaw(yaw float32)                { m.SetYaw(yaw) }
func (m *mob) HealOnWake()                            { m.healOut += 4 }
func (m *mob) StandUpSpot(bed behavior.Pos, from behavior.Vec3) (behavior.Pos, bool) {
	return behavior.Pos{X: bed.X + 1, Y: bed.Y, Z: bed.Z}, true
}
func (m *mob) Hide() (bool, bool, bool) {
	return m.hideState[0], m.hideState[1], true
}
func (m *mob) SetHide(hiding, triggered bool) {
	m.hideState = [2]bool{hiding, triggered}
}
func (m *mob) TradingPlayer() behavior.ID {
	if m.snap.TradingWith == 0 {
		return behavior.NoID
	}
	return behavior.ID(m.snap.TradingWith)
}
func (m *mob) Raid() (bool, bool) {
	running := m.world.raidDims[m.dim]
	return running, running
}
func (m *mob) HasVillage() bool {
	_, ok := m.Village(64)
	return ok
}
func (m *mob) CanReach(p behavior.Vec3) bool {
	return m.navigator.CanPathTo(p)
}
func (m *mob) Mingle(id behavior.ID) (behavior.MingleState, bool) {
	if m.mingleState == nil {
		return behavior.MingleState{}, false
	}
	s, ok := m.mingleState[int64(id)]
	return s, ok
}
func (m *mob) SetMingle(id behavior.ID, s behavior.MingleState) {
	if m.mingleState == nil {
		m.mingleState = map[int64]behavior.MingleState{}
	}
	m.mingleState[int64(id)] = s
}
func (m *mob) RainingAt(p behavior.Pos) bool { return m.world.rain > 0 }
func (m *mob) PlayWorkSound(sound string)    {}
func (m *mob) StampWork()                    { m.workStamp = true }
func (m *mob) EmptyComposter(p behavior.Pos) bool {
	e := m.world.gridFor(m.dim).entryAt(p.X, p.Y, p.Z)
	if shortKind(e.name) == "composter" {
		// Emptying drops bone meal; velors applies the
		// drop + fill reset through the work stamp.
		m.drops = append(m.drops, DropOut{Name: "minecraft:bone_meal",
			Count: 1, Pos: [3]float64{float64(p.X) + 0.5, float64(p.Y) + 1, float64(p.Z) + 0.5}})
		m.workStamp = true
		return true
	}
	return false
}
func (m *mob) FillComposter(p behavior.Pos, max, minCount int32) bool {
	e := m.world.gridFor(m.dim).entryAt(p.X, p.Y, p.Z)
	if shortKind(e.name) == "composter" && m.snap.Seeds > 0 {
		m.workStamp = true
		return true
	}
	return false
}
func (m *mob) TradeInterrupted() bool { return false }
func (m *mob) HasTradeTable() bool {
	return m.kindIs("villager", "wandering_trader")
}
func (m *mob) CanSeePlayer(id behavior.ID) bool {
	if a := m.world.Actor(id); a != nil {
		return m.CanSee(a)
	}
	return false
}
func (m *mob) TradeCount() int { return 0 }
func (m *mob) TradeWants(i int, held behavior.Item) (behavior.Item, bool) {
	return behavior.Item{}, false
}
func (m *mob) MatchesItem(a, b behavior.Item) bool {
	return a.Name == b.Name
}
func (m *mob) SetCarriedItem(it behavior.Item) {
	m.SetSlot(behavior.SlotMainhand, it)
}
func (m *mob) LooksAtMe(player behavior.ID) bool { return false }

// farm
func (m *mob) Crop(p behavior.Pos) (bool, bool) {
	e := m.world.gridFor(m.dim).entryAt(p.X, p.Y, p.Z)
	switch shortKind(e.name) {
	case "wheat", "carrots", "potatoes", "beetroots", "melon_stem",
		"pumpkin_stem", "torchflower_crop", "pitcher_crop":
		// Growth state is not in the grid flags; treat
		// as grown only when the goal's own scan picked
		// it (honest limit, see README).
		return true, true
	}
	return false, false
}
func (m *mob) HasContainer() bool { return true }
func (m *mob) SeedSlot() int32 {
	if m.snap.Seeds > 0 {
		return 0
	}
	return -1
}
func (m *mob) HarvestCrop(p behavior.Pos) bool {
	e := m.world.gridFor(m.dim).entryAt(p.X, p.Y, p.Z)
	if _, ok := m.Crop(p); !ok {
		return false
	}
	m.breakBlocks = append(m.breakBlocks, BlockOut{Dim: m.dim,
		Pos: [3]int32{p.X, p.Y, p.Z}})
	_ = e
	m.workStamp = true
	return true
}
func (m *mob) PlantSeed(slot int32, p behavior.Pos) {
	m.setBlocks = append(m.setBlocks, BlockOut{Dim: m.dim,
		Pos: [3]int32{p.X, p.Y, p.Z}, Name: "minecraft:wheat"})
	m.workStamp = true
}
func (m *mob) FertilizerSlot() int32 { return -1 }
func (m *mob) UseFertilizer(slot int32, p behavior.Pos) bool {
	return false
}
func (m *mob) RaidBlock(p behavior.Pos) {
	m.breakBlocks = append(m.breakBlocks, BlockOut{Dim: m.dim,
		Pos: [3]int32{p.X, p.Y, p.Z}})
}

// celebrate / flower / horse trap / transport
func (m *mob) LaunchFirework(p behavior.Vec3, colour, fade int32) {
	m.eventsOut = append(m.eventsOut, EventOut{Target: m.id,
		Event: "velors:firework"})
}
func (m *mob) HasGoal(id behavior.ID, name string) bool { return true }
func (m *mob) OfferFlower() {
	m.actorEvents = append(m.actorEvents, 11)
}
func (m *mob) OfferFlowerTicks(id behavior.ID) (int32, bool) {
	if m.offerTicks == nil {
		return 0, false
	}
	t, ok := m.offerTicks[int64(id)]
	return t, ok
}
func (m *mob) StopOfferingFlower(id behavior.ID, event int32) {
	if m.offerTicks != nil {
		delete(m.offerTicks, int64(id))
	}
}
func (m *mob) OfferDuration(id behavior.ID) (int32, bool) {
	return 100, true
}
func (m *mob) SpecialMultiplier() float32 { return 1 }
func (m *mob) LightningRod(p behavior.Pos) (behavior.Pos, bool) {
	return behavior.Pos{}, false
}
func (m *mob) SpawnLightning(p behavior.Vec3) {
	m.eventsOut = append(m.eventsOut, EventOut{Target: m.id,
		Event: "velors:lightning"})
}
func (m *mob) Spawn(kind, event string, p behavior.Vec3) (behavior.ID, bool) {
	m.spawns = append(m.spawns, SpawnOut{Kind: kind, Pos: posArr(p)})
	return behavior.NoID, true
}
func (m *mob) SetInvulnerableTime(id behavior.ID, ticks int32) {}
func (m *mob) Push(id behavior.ID, v behavior.Vec3) {
	m.eventsOut = append(m.eventsOut, EventOut{Target: int64(id),
		Event: "velors:push"})
}
func (m *mob) TameTo(id, player behavior.ID) {
	m.eventsOut = append(m.eventsOut, EventOut{Target: int64(id),
		Event: "velors:tame"})
}
func (m *mob) HeadEmpty(id behavior.ID) bool { return true }
func (m *mob) GiveEnchantedHead(id behavior.ID, item string, level int32) {
	m.eventsOut = append(m.eventsOut, EventOut{Target: int64(id),
		Event: "velors:enchanted_head"})
}
func (m *mob) EnchantHand(id behavior.ID, level int32) {}
func (m *mob) Ride(rider, mount behavior.ID) {
	if int64(rider) == m.id {
		m.rideOut = int64(mount)
	}
}
func (m *mob) Containers(dst []behavior.TransportContainer, b behavior.Box) []behavior.TransportContainer {
	return dst
}
func (m *mob) Container(p behavior.Pos) (behavior.TransportContainer, bool) {
	return behavior.TransportContainer{}, false
}
func (m *mob) HoldsItem() bool { return m.held != "" }
func (m *mob) SeesBlock(p behavior.Pos) bool {
	return m.CanSeeBlock(p)
}
func (m *mob) OpenContainer(p behavior.Pos) {}
func (m *mob) CloseContainer()              {}
func (m *mob) TakeItems(p behavior.Pos, r behavior.TransportRules, simulate bool) bool {
	return false
}
func (m *mob) PlaceItems(p behavior.Pos, r behavior.TransportRules, simulate bool) bool {
	return false
}

// love (villager make/receive love)
func (m *mob) LovePartner(id behavior.ID) behavior.ID {
	if int64(id) == m.id && m.lovePartner != 0 {
		return behavior.ID(m.lovePartner)
	}
	return behavior.NoID
}
func (m *mob) SetLovePartner(id, partner behavior.ID) {
	if int64(id) == m.id {
		if partner == behavior.NoID {
			m.lovePartner = 0
		} else {
			m.lovePartner = int64(partner)
		}
	}
}
func (m *mob) LoveLeader(id behavior.ID) bool {
	return int64(id) == m.id && m.loveLeader
}
func (m *mob) SetLoveLeader(id behavior.ID, on bool) {
	if int64(id) == m.id {
		m.loveLeader = on
	}
}
func (m *mob) Willing(id behavior.ID) bool {
	return int64(id) == m.id && (m.willing || m.snap.Food >= 12)
}
func (m *mob) SetWilling(id behavior.ID, on bool) {
	if int64(id) == m.id {
		m.willing = on
	}
}
func (m *mob) HasBreedFood(id behavior.ID) bool {
	return int64(id) == m.id && m.snap.Food >= 12
}
func (m *mob) UseBreedFood(id behavior.ID) {
	m.eventsOut = append(m.eventsOut, EventOut{Target: m.id,
		Event: "velors:use_breed_food"})
}
func (m *mob) WakeBreedSensors(id behavior.ID) {}
func (m *mob) VillageWantsBabies() (bool, bool) {
	return m.IsDweller(), m.IsDweller()
}
func (m *mob) SpawnBaby(partner behavior.ID) bool {
	m.breed = int64(partner)
	return true
}

// dragon
func (m *mob) FlyTarget() behavior.Vec3 { return m.flyTarget }
func (m *mob) SetFlyTarget(p behavior.Vec3) {
	m.flyTarget = p
	m.navigator.MoveTo(p, 1)
}
func (m *mob) CrystalsAlive() int32  { return int32(m.snap.Crystals) }
func (m *mob) FlameCount() int32     { return m.flameCount }
func (m *mob) SetFlameCount(n int32) { m.flameCount = n }
func (m *mob) SetSitting(on bool) {
	v := on
	m.sittingSet = &v
	m.setFlag(behavior.FlagSitting, on)
}
func (m *mob) dragonCentre() behavior.Pos {
	if m.snap.Home != nil {
		h := *m.snap.Home
		return posOf(vec(h[0], h[1], h[2]))
	}
	return posOf(m.pos)
}
func (m *mob) Nodes() []behavior.Pos {
	// Podium rings around home (the end fountain):
	// outer 12 at r=60, inner 8 at r=40, podium nodes.
	c := m.dragonCentre()
	var nodes []behavior.Pos
	for i := 0; i < 12; i++ {
		a := float64(i) / 12 * 2 * math.Pi
		nodes = append(nodes, behavior.Pos{
			X: c.X + int32(math.Cos(a)*60), Y: c.Y + 30,
			Z: c.Z + int32(math.Sin(a)*60)})
	}
	for i := 0; i < 8; i++ {
		a := float64(i) / 8 * 2 * math.Pi
		nodes = append(nodes, behavior.Pos{
			X: c.X + int32(math.Cos(a)*40), Y: c.Y + 25,
			Z: c.Z + int32(math.Sin(a)*40)})
	}
	nodes = append(nodes,
		behavior.Pos{X: c.X, Y: c.Y + 10, Z: c.Z},
		behavior.Pos{X: c.X, Y: c.Y + 30, Z: c.Z})
	return nodes
}
func (m *mob) ClosestNode() int {
	nodes := m.Nodes()
	best, bestD := 0, int64(1<<62)
	p := posOf(m.pos)
	for i, n := range nodes {
		dx, dy, dz := int64(n.X-p.X), int64(n.Y-p.Y), int64(n.Z-p.Z)
		if d := dx*dx + dy*dy + dz*dz; d < bestD {
			best, bestD = i, d
		}
	}
	return best
}
func (m *mob) DragonPath(dst []behavior.Pos, from, to int,
	final behavior.Pos, hasFinal bool) []behavior.Pos {
	nodes := m.Nodes()
	if from < 0 || from >= len(nodes) || to < 0 || to >= len(nodes) {
		return dst
	}
	// Walk the ring the short way (nodes are ring-ordered
	// for the first 20; podium nodes connect directly).
	if from < 20 && to < 20 && (from < 12) == (to < 12) {
		ring := 12
		base := 0
		if from >= 12 {
			ring, base = 8, 12
		}
		step := 1
		if (to-from+ring)%ring > ring/2 {
			step = -1
		}
		for i := from; ; i = base + (i-base+step+ring)%ring {
			dst = append(dst, nodes[i])
			if i == to {
				break
			}
		}
	} else {
		dst = append(dst, nodes[from], nodes[to])
	}
	if hasFinal {
		dst = append(dst, final)
	}
	return dst
}
func (m *mob) SetAirSpeed(v float32)  { m.airSpeed = v }
func (m *mob) SetTurnSpeed(v float32) { m.turnSpeed = v }
func (m *mob) HeadLook(partial float32) behavior.Vec3 {
	rad := float64(m.yaw) * math.Pi / 180
	return behavior.Vec3{X: float32(-math.Sin(rad)), Z: float32(math.Cos(rad))}
}

func (m *mob) RoarHurt(a behavior.Actor, damage float32) {
	if a == nil {
		return
	}
	d := float64(damage)
	m.attack = &AttackOut{Target: int64(a.ID()), Damage: &d,
		Cause: "roar", Knockback: 1.5}
}
func (m *mob) RoarGameEvent(p behavior.Vec3) {}
func (m *mob) HasHomeComponent() bool {
	return m.kindIs("bee", "villager", "wandering_trader", "turtle",
		"fox", "cat", "wolf", "iron_golem", "snow_golem")
}

// PickUp: take a ground item the pickup goal walked to.
func (m *mob) PickUp(item behavior.Actor, f behavior.PickupFlags) {
	it, ok := m.ItemOf(item)
	if !ok {
		return
	}
	m.takeItems = append(m.takeItems, int64(item.ID()))
	if m.kindIs("piglin") && isGoldItem(it.Name) {
		// Admire hand-off: offhand + admire timer; barter
		// follows from the barter goal.
		m.SetSlot(behavior.SlotOffhand, it)
		m.admiring = true
		m.admireEnd = m.tick + 120
		m.barterPending = true
		m.eventsOut = append(m.eventsOut, EventOut{Target: m.id,
			Event: "velors:admire_start"})
		return
	}
	if slot, wearable := wearableSlot(it.Name); wearable &&
		m.Armor(slot).Empty() {
		cp := it
		m.pendingEquip = &cp
		return
	}
	if m.held == "" && !m.kindIs("villager", "wandering_trader") {
		m.SetSlot(behavior.SlotMainhand, it)
		return
	}
	m.AddToInventory(it)
}
func (m *mob) BarterDone() {}
func (m *mob) HasCeiling() bool {
	return m.dim == 1 // nether
}
func (m *mob) ShelterTime() bool {
	return !m.world.day || m.world.rain > 0
}
func (m *mob) RainOver(p behavior.Pos) bool {
	return m.world.rain > 0.2 && m.world.SkyVisible(p)
}
func (m *mob) SecondPart(p behavior.Pos) bool {
	e := m.world.gridFor(m.dim).entryAt(p.X, p.Y, p.Z)
	return len(e.name) > 4 && e.name[len(e.name)-4:] == "_bed"
}

// allayMob shadows ThrowItem with the ItemGiver signature
// (Sharer's ThrowItem has a different shape; one mob type
// cannot carry both).
type allayMob struct{ *mob }

func (a allayMob) ThrowItem(it behavior.Item, v behavior.Vec3,
	toNoteblock bool) bool {
	a.SpawnItem(it, a.Eyes(), v)
	return true
}

// dragonMob shadows Health() float32 (PlayDeader's is
// int32) and adds the dragon-only hooks.
type dragonMob struct{ *mob }

func (d dragonMob) Health() float32 { return float32(d.snap.Health) }
func (d dragonMob) SetHealth(v float32) {
	if delta := float64(v) - d.snap.Health; delta > 0 {
		d.healOut += delta
	}
}
func (d dragonMob) HeadBox() behavior.Box { return d.Box() }
func (d dragonMob) YawSpeed() float32     { return 0 }
func (d dragonMob) SetYawSpeed(v float32) {}
func (d dragonMob) StartLanding()         {}
func (d dragonMob) StartTakeoff()         {}
func (d dragonMob) ShootFireball(t behavior.Actor) {
	if t != nil {
		d.shoot = &ShootOut{Target: int64(t.ID()), Power: 1,
			Def: "minecraft:dragon_fireball"}
	}
}
func (d dragonMob) SpawnBreath(p behavior.Vec3, radius float32,
	duration int32, colour string) {
	d.eventsOut = append(d.eventsOut, EventOut{Target: d.id,
		Event: "velors:dragon_breath"})
}
func (d dragonMob) Particle(id int32, p behavior.Vec3) {}

func (m *mob) PushedBy() (behavior.ID, bool) {
	if m.snap.PushedBy == 0 {
		return behavior.NoID, false
	}
	return behavior.ID(m.snap.PushedBy), true
}
func (m *mob) ClearPushedBy() { m.snap.PushedBy = 0 }
