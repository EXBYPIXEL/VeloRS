// Command bedrock-entity-sidecar is a separate process that imports
// the Bedrock entity library (github.com/helix-bedrock/entity, cloned
// at install time, never vendored into velors) and owns mob AI for
// velors over stdin/stdout JSON lines when mobai=bedrock. Same
// pattern as the worldgen sidecar: Bedrock stays on this binary under
// its PolyForm Noncommercial terms; velors (LGPL) talks IPC only.
//
// Ownership: Bedrock goal selectors decide targeting, movement and
// combat. Movement waypoints come from Bedrock's own pathfinder
// (entity/path) over the real block grid velors sends; combat
// intents come from the melee/ranged/swell/beam/sonic goals.
// velors only applies the decision (physics integration + events);
// its local goals/pathing/combat do not run for bedrock mobs, and
// there is no fallback to them when this process is unavailable.
//
// IPC protocol v3: tick requests arrive framed ("V3" +
// u32 LE header length + u32 LE blob length + JSON header
// + binary grid-cell blob, no base64); hello/shutdown and
// legacy v2 tick requests stay one JSON object per line.
// Replies are always one JSON line. A grid whose content
// is unchanged is omitted by the sender; the cached copy
// here stays authoritative until a fresh grid arrives.
//
//	{"type":"hello"} -> {"type":"hello","engine":"bedrock-entity",...}
//	{"type":"tick","v":2,"tick":N,"day":true,"difficulty":2,
//	 "mobs":[...],"players":[...],"grids":[...]}
//	  -> {"type":"decisions","v":2,"decisions":[{id,target,move,
//	      speed,look,attack,shoot,swell,jump,vel,...}]}
//
// Grids are palette-encoded block snapshots around the mobs
// (81x25x81, resent every few ticks, cached here per dimension).
// See README.md for the full spec and honest coverage limits.
package main

import (
	"bufio"
	"encoding/base64"
	"encoding/binary"
	"encoding/json"
	"fmt"
	"io"
	"math"
	"math/rand"
	"os"
	"reflect"
	"strings"
	"unsafe"

	"github.com/helix-bedrock/entity/behavior"
	"github.com/helix-bedrock/entity/goal"
	"github.com/helix-bedrock/entity/path"
)

// ---- wire types ----

type MobIn struct {
	ID         int64       `json:"id"`
	Kind       string      `json:"kind"`
	Dim        int         `json:"dim"`
	X          float64     `json:"x"`
	Y          float64     `json:"y"`
	Z          float64     `json:"z"`
	VX         float64     `json:"vx"`
	VY         float64     `json:"vy"`
	VZ         float64     `json:"vz"`
	Yaw        float64     `json:"yaw"`
	Pitch      float64     `json:"pitch"`
	HeadYaw    float64     `json:"head_yaw"`
	Health     float64     `json:"health"`
	MaxHealth  float64     `json:"max_health"`
	Category   string      `json:"category"`
	Behavior   string      `json:"behavior"`
	Width      float64     `json:"width"`
	Height     float64     `json:"height"`
	Speed      float64     `json:"speed"` // blocks/second
	Follow     float64     `json:"follow"`
	Flies      bool        `json:"flies"`
	OnGround   bool        `json:"on_ground"`
	InWater    bool        `json:"in_water"`
	UnderWater bool        `json:"under_water"`
	InLava     bool        `json:"in_lava"`
	OnFire     bool        `json:"on_fire"`
	Baby       bool        `json:"baby"`
	Sitting    bool        `json:"sitting"`
	Angry      bool        `json:"angry"`
	InLove     bool        `json:"in_love"`
	Owner      int64       `json:"owner"`
	Target     int64       `json:"target"`
	HurtBy     int64       `json:"hurt_by"`
	Held       *string     `json:"held"`
	Swell      int32       `json:"swell"`
	Fuse       int64       `json:"fuse"`
	Ignited    bool        `json:"ignited"`
	Home       *[3]float64 `json:"home"`
	// Extended snapshot (protocol v2 optional fields; older
	// velors builds omit them and the goals that read them
	// stay inert rather than guessing).
	Armor       []*string `json:"armor,omitempty"`
	HeldBlock   *string   `json:"held_block,omitempty"`
	CanPickUp   bool      `json:"can_pick_up,omitempty"`
	Saddled     bool      `json:"saddled,omitempty"`
	Rider       int64     `json:"rider,omitempty"`
	LeashedBy   int64     `json:"leashed_by,omitempty"`
	Sheared     bool      `json:"sheared,omitempty"`
	Size        int       `json:"size,omitempty"`
	Charged     bool      `json:"charged,omitempty"`
	Nectar      bool      `json:"nectar,omitempty"`
	Air         int       `json:"air,omitempty"`
	TradingWith int64     `json:"trading_with,omitempty"`
	Profession  string    `json:"profession,omitempty"`
	Bed         *[3]int32 `json:"bed,omitempty"`
	Bell        *[3]int32 `json:"bell,omitempty"`
	Workstation *[3]int32 `json:"workstation,omitempty"`
	Sleeping    bool      `json:"sleeping,omitempty"`
	Food        int       `json:"food,omitempty"`
	Seeds       int       `json:"seeds,omitempty"`
	Anger       int       `json:"anger,omitempty"`
	Crystals    int       `json:"crystals,omitempty"`
	Offhand     *string   `json:"offhand,omitempty"`
	Inventory   []StackIn `json:"inventory,omitempty"`
	AdmireUntil uint64    `json:"admire_until,omitempty"`
	Named       bool      `json:"named,omitempty"`
	PushedBy    int64     `json:"pushed_by,omitempty"`
}

type StackIn struct {
	Name  string `json:"name"`
	Count int    `json:"count"`
}

type ItemEntityIn struct {
	ID          int64   `json:"id"`
	Name        string  `json:"name"`
	Count       int     `json:"count"`
	Dim         int     `json:"dim"`
	X           float64 `json:"x"`
	Y           float64 `json:"y"`
	Z           float64 `json:"z"`
	PickupDelay int     `json:"pickup_delay,omitempty"`
}

type PlayerIn struct {
	ID        int64     `json:"id"`
	Dim       int       `json:"dim"`
	X         float64   `json:"x"`
	Y         float64   `json:"y"`
	Z         float64   `json:"z"`
	VX        float64   `json:"vx"`
	VY        float64   `json:"vy"`
	VZ        float64   `json:"vz"`
	Yaw       float64   `json:"yaw"`
	Pitch     float64   `json:"pitch"`
	GameMode  int       `json:"gamemode"`
	Health    float64   `json:"health"`
	Held      *string   `json:"held"`
	Armour    float64   `json:"armour_cov"`
	Armor     []*string `json:"armor,omitempty"`
	Sprinting bool      `json:"sprinting,omitempty"`
}

type GridIn struct {
	Dim       int                  `json:"dim"`
	Origin    [3]int32             `json:"origin"`
	Size      [3]int               `json:"size"`
	Palette   [][2]json.RawMessage `json:"palette"`
	CellBytes int                  `json:"cell_bytes"`
	Cells     string               `json:"cells"`
	// Protocol v3: cells travel in the frame blob, in
	// grid order; CellsLen is this grid's slice length.
	CellsLen int    `json:"cells_len,omitempty"`
	raw      []byte `json:"-"`
}

type Request struct {
	Type        string         `json:"type"`
	Tick        uint64         `json:"tick"`
	Day         bool           `json:"day"`
	Time        int32          `json:"time"`
	Difficulty  int            `json:"difficulty"`
	Peaceful    bool           `json:"peaceful"`
	MobGriefing bool           `json:"mob_griefing"`
	Rain        float64        `json:"rain"`
	Mobs        []MobIn        `json:"mobs"`
	Players     []PlayerIn     `json:"players"`
	Grids       []GridIn       `json:"grids"`
	Items       []ItemEntityIn `json:"items,omitempty"`
	RaidDims    []int          `json:"raid_dims,omitempty"`
}

type AttackOut struct {
	Target    int64    `json:"target"`
	Damage    *float64 `json:"damage,omitempty"`
	Knockback float64  `json:"knockback,omitempty"`
	Cause     string   `json:"cause,omitempty"`
}

type ShootOut struct {
	Target int64       `json:"target"`
	Power  float64     `json:"power"`
	Def    string      `json:"def,omitempty"`
	From   *[3]float64 `json:"from,omitempty"`
	Dir    *[3]float64 `json:"dir,omitempty"`
}

type BlockOut struct {
	Dim  int      `json:"dim"`
	Pos  [3]int32 `json:"pos"`
	Name string   `json:"name,omitempty"`
}

type Decision struct {
	ID          int64       `json:"id"`
	Target      int64       `json:"target"`
	Move        *[3]float64 `json:"move,omitempty"`
	Speed       float64     `json:"speed,omitempty"` // blocks/second
	Look        *[3]float64 `json:"look,omitempty"`
	Attack      *AttackOut  `json:"attack,omitempty"`
	Shoot       *ShootOut   `json:"shoot,omitempty"`
	Swell       int32       `json:"swell,omitempty"`
	Jump        bool        `json:"jump,omitempty"`
	Vel         *[3]float64 `json:"vel,omitempty"`
	Teleport    *[3]float64 `json:"teleport,omitempty"`
	Panic       bool        `json:"panic,omitempty"`
	Sitting     *bool       `json:"sitting,omitempty"`
	Breed       int64       `json:"breed,omitempty"`
	SetBlocks   []BlockOut  `json:"set_blocks,omitempty"`
	BreakBlocks []BlockOut  `json:"break_blocks,omitempty"`
	Spawns      []SpawnOut  `json:"spawns,omitempty"`
	Drops       []DropOut   `json:"drops,omitempty"`
	RemoveSelf  bool        `json:"remove_self,omitempty"`
	Doors       []DoorOut   `json:"doors,omitempty"`
	HeldSet     bool        `json:"held_set,omitempty"`
	Held        *string     `json:"held,omitempty"`
	ArmorSet    []ArmorOut  `json:"armor_set,omitempty"`
	Effect      *EffectOut  `json:"effect,omitempty"`
	Heal        float64     `json:"heal,omitempty"`
	ActorEvents []int       `json:"actor_events,omitempty"`
	Sleeping    *bool       `json:"sleeping,omitempty"`
	PoiClaim    *PoiOut     `json:"poi_claim,omitempty"`
	AngerDelta  int         `json:"anger_delta,omitempty"`
	WorkStamp   bool        `json:"work_stamp,omitempty"`
	HomeSet     *[3]float64 `json:"home_set,omitempty"`
	Ride        int64       `json:"ride,omitempty"`
	TakeItems   []int64     `json:"take_items,omitempty"`
	Inventory   []StackIn   `json:"inventory,omitempty"`
	InvSet      bool        `json:"inv_set,omitempty"`
	Events      []EventOut  `json:"events,omitempty"`
}

type SpawnOut struct {
	Kind string     `json:"kind"`
	Pos  [3]float64 `json:"pos"`
	Baby bool       `json:"baby,omitempty"`
}

type DropOut struct {
	Name  string     `json:"name"`
	Count int        `json:"count"`
	Pos   [3]float64 `json:"pos"`
	Vel   [3]float64 `json:"vel,omitempty"`
}

type DoorOut struct {
	Pos  [3]int32 `json:"pos"`
	Open bool     `json:"open"`
}

type ArmorOut struct {
	Slot int     `json:"slot"`
	Name *string `json:"name"`
}

type EffectOut struct {
	Name      string `json:"name"`
	Amplifier int    `json:"amplifier,omitempty"`
	Ticks     int    `json:"ticks"`
}

type PoiOut struct {
	Kind string   `json:"kind"` // bed | bell | workstation
	Pos  [3]int32 `json:"pos"`
}

type EventOut struct {
	Target int64  `json:"target"`
	Event  string `json:"event"`
}

// Palette flag bits, mirrored from velors bedrock_entity::block_flags.
const (
	flagSolid     = 1
	flagWater     = 2
	flagLava      = 4
	flagDoor      = 8
	flagFence     = 16
	flagSlab      = 32
	flagStairs    = 64
	flagTrapdoor  = 128
	flagLeaves    = 256
	flagHurts     = 512
	flagClimbable = 1024
	flagOpen      = 2048
	flagGate      = 4096
)

type paletteEntry struct {
	name  string
	flags uint32
}

type grid struct {
	dim     int
	origin  [3]int32
	size    [3]int
	palette []paletteEntry
	cells   []uint16
}

// decodeGridInto decodes a grid snapshot, reusing the cached
// grid's cell buffer and the world's base64 scratch (a grid is
// 81x25x81 cells, resent every few ticks). Cells arrive either
// binary in the v3 frame blob (in.raw) or base64 in the legacy
// JSON line. On error the cached grid is left untouched.
func (w *world) decodeGridInto(old *grid, in GridIn) (*grid, error) {
	// Bounds first: a malformed frame must not allocate
	// an unbounded grid.
	if in.Size[0] <= 0 || in.Size[1] <= 0 || in.Size[2] <= 0 ||
		in.Size[0] > 512 || in.Size[1] > 512 || in.Size[2] > 512 ||
		len(in.Palette) == 0 || len(in.Palette) > 65536 {
		return nil, fmt.Errorf("grid size/palette out of bounds")
	}
	raw := in.raw
	if raw == nil {
		need := base64.StdEncoding.DecodedLen(len(in.Cells))
		if cap(w.gridRaw) < need {
			w.gridRaw = make([]byte, need)
		}
		n, err := base64.StdEncoding.Decode(w.gridRaw[:need], []byte(in.Cells))
		if err != nil {
			return nil, err
		}
		raw = w.gridRaw[:n]
	}
	palette := make([]paletteEntry, 0, len(in.Palette))
	for _, p := range in.Palette {
		var name string
		var flags uint32
		if err := json.Unmarshal(p[0], &name); err != nil {
			return nil, err
		}
		if err := json.Unmarshal(p[1], &flags); err != nil {
			return nil, err
		}
		palette = append(palette, paletteEntry{name, flags})
	}
	cells := in.Size[0] * in.Size[1] * in.Size[2]
	g := old
	if g == nil {
		g = &grid{}
	}
	g.dim, g.origin, g.size, g.palette = in.Dim, in.Origin, in.Size, palette
	if cap(g.cells) < cells {
		g.cells = make([]uint16, cells)
	} else {
		g.cells = g.cells[:cells]
	}
	if in.CellBytes == 2 {
		for i := 0; i < cells && 2*i+1 < len(raw); i++ {
			g.cells[i] = uint16(raw[2*i]) | uint16(raw[2*i+1])<<8
		}
	} else {
		for i := 0; i < cells && i < len(raw); i++ {
			g.cells[i] = uint16(raw[i])
		}
	}
	return g, nil
}

// entryAt returns the palette entry at a block position; outside
// the grid is air (the honest grid limit, +-40 blocks).
func (g *grid) entryAt(x, y, z int32) paletteEntry {
	if g == nil {
		return paletteEntry{"minecraft:air", 0}
	}
	lx, ly, lz := x-g.origin[0], y-g.origin[1], z-g.origin[2]
	if lx < 0 || ly < 0 || lz < 0 ||
		int(lx) >= g.size[0] || int(ly) >= g.size[1] || int(lz) >= g.size[2] {
		return paletteEntry{"minecraft:air", 0}
	}
	idx := g.cells[((int(ly)*g.size[2])+int(lz))*g.size[0]+int(lx)]
	if int(idx) >= len(g.palette) {
		return paletteEntry{"minecraft:air", 0}
	}
	return g.palette[idx]
}

func (g *grid) topSolid(x, z int32) int32 {
	if g == nil {
		return 63
	}
	for y := g.origin[1] + int32(g.size[1]) - 1; y >= g.origin[1]; y-- {
		if g.entryAt(x, y, z).flags&flagSolid != 0 {
			return y + 1
		}
	}
	return g.origin[1]
}

// ---- random (behavior.Random) ----

type rng struct{ r *rand.Rand }

func (g *rng) NextInt(n int32) int32 {
	if n <= 0 {
		return 0
	}
	return g.r.Int31n(n)
}
func (g *rng) NextFloat() float32    { return g.r.Float32() }
func (g *rng) NextBool() bool        { return g.r.Intn(2) == 0 }
func (g *rng) NextGaussian() float32 { return float32(g.r.NormFloat64()) }

func vec(x, y, z float64) behavior.Vec3 {
	return behavior.Vec3{X: float32(x), Y: float32(y), Z: float32(z)}
}
func posOf(v behavior.Vec3) behavior.Pos {
	return behavior.Pos{
		X: int32(math.Floor(float64(v.X))),
		Y: int32(math.Floor(float64(v.Y))),
		Z: int32(math.Floor(float64(v.Z))),
	}
}
func shortKind(kind string) string {
	if i := strings.LastIndex(kind, ":"); i >= 0 {
		return kind[i+1:]
	}
	return kind
}

// ---- actor view (players and other mobs) ----

type actor struct {
	id          int64
	kind        string
	category    string
	pos         behavior.Vec3
	vel         behavior.Vec3
	yaw         float32
	pitch       float32
	width       float32
	height      float32
	player      bool
	alive       bool
	target      int64
	gamemode    int
	dim         int
	owner       int64
	held        string
	armour      float32
	baby        bool
	inLove      bool
	angry       bool
	sitting     bool
	armor       [4]string
	itemName    string // ground item entities
	itemCount   int
	pickupDelay int
	rider       int64
	// Actor flags by BDS flag number (all wired goals use
	// ids < 128): a bitmask instead of a map allocated per
	// actor per tick. flagExtra only exists if a goal ever
	// touches an id outside the mask.
	flagBits  [2]uint64
	flagExtra map[int]bool
}

func (a *actor) ID() behavior.ID    { return behavior.ID(a.id) }
func (a *actor) Pos() behavior.Vec3 { return a.pos }
func (a *actor) Eyes() behavior.Vec3 {
	return behavior.Vec3{X: a.pos.X, Y: a.pos.Y + a.height*0.85, Z: a.pos.Z}
}
func (a *actor) Box() behavior.Box {
	hw := a.width / 2
	return behavior.Box{
		Min: behavior.Vec3{X: a.pos.X - hw, Y: a.pos.Y, Z: a.pos.Z - hw},
		Max: behavior.Vec3{X: a.pos.X + hw, Y: a.pos.Y + a.height, Z: a.pos.Z + hw},
	}
}
func (a *actor) Alive() bool     { return a.alive }
func (a *actor) Removed() bool   { return !a.alive }
func (a *actor) Pickable() bool  { return true }
func (a *actor) Interacts() bool { return a.gamemode != behavior.GameModeSpectator }
func (a *actor) IsMob() bool     { return true }
func (a *actor) IsPlayer() bool  { return a.player }
func (a *actor) Flag(n int) bool {
	if n >= 0 && n < 128 {
		return a.flagBits[n>>6]&(1<<(uint(n)&63)) != 0
	}
	return a.flagExtra[n]
}

func (a *actor) setFlag(n int, on bool) {
	if n >= 0 && n < 128 {
		if on {
			a.flagBits[n>>6] |= 1 << (uint(n) & 63)
		} else {
			a.flagBits[n>>6] &^= 1 << (uint(n) & 63)
		}
		return
	}
	if a.flagExtra == nil {
		a.flagExtra = map[int]bool{}
	}
	a.flagExtra[n] = on
}
func (a *actor) Type() string { return a.kind }
func (a *actor) GameMode() int {
	if a.player {
		return a.gamemode
	}
	return -1
}
func (a *actor) Riders() []behavior.ID { return nil }
func (a *actor) Vehicle() behavior.ID  { return behavior.NoID }
func (a *actor) Owner() behavior.ID {
	if a.owner == 0 {
		return behavior.NoID
	}
	return behavior.ID(a.owner)
}
func (a *actor) Team() int      { return 0 }
func (a *actor) Dimension() int { return a.dim }
func (a *actor) HeadRotation() (float32, float32) {
	return a.pitch, a.yaw
}
func (a *actor) BodyYaw() float32 { return a.yaw }
func (a *actor) Invulnerable() bool {
	return a.player && a.gamemode == behavior.GameModeCreative
}
func (a *actor) HasHealth() bool { return true }
func (a *actor) Targetable() bool {
	return !a.player || a.gamemode == behavior.GameModeSurvival ||
		a.gamemode == behavior.GameModeAdventure
}
func (a *actor) Monster() bool { return a.category == "hostile" }
func (a *actor) ArmourCoverage() float32 {
	return a.armour
}
func (a *actor) WearsHeadOf(string) bool { return false }
func (a *actor) Target() behavior.ID {
	if a.target == 0 {
		return behavior.NoID
	}
	return behavior.ID(a.target)
}
func (a *actor) HijacksMount() bool         { return false }
func (a *actor) LastHurtByMob() behavior.ID { return behavior.NoID }
func (a *actor) LastHurtMob() (behavior.ID, int32) {
	return behavior.NoID, 0
}
func (a *actor) BlocksSpace() bool { return false }
func (a *actor) AttachPos(int) behavior.Vec3 {
	return a.Eyes()
}

// ---- the mob a goal set runs for: snapshot state in,
// intents out. Implements behavior.Mob plus the extra goal
// interfaces (Attacker, Ranged, Firer, Creeper, Guardian,
// Sonic, Rammer, Swooper, Slime, Squid, Breeder). ----

type mob struct {
	*actor
	world     *world
	navigator *nav
	snap      MobIn
	tick      uint64
	hurtBy    int64

	// per-tick intent outputs, reset before the selector tick
	look        *behavior.Vec3
	attack      *AttackOut
	shoot       *ShootOut
	jump        bool
	velSet      *behavior.Vec3
	teleport    *behavior.Vec3
	panicking   bool
	sittingSet  *bool
	breed       int64
	setBlocks   []BlockOut
	breakBlocks []BlockOut
	yawSet      bool

	// extended intents (reset per tick)
	spawns      []SpawnOut
	drops       []DropOut
	removeSelf  bool
	doors       []DoorOut
	heldSet     bool
	heldOut     *string
	armorSet    []ArmorOut
	effectOut   *EffectOut
	healOut     float64
	actorEvents []int
	sleepingSet *bool
	poiClaim    *PoiOut
	angerDelta  int
	workStamp   bool
	homeSet     *[3]float64
	rideOut     int64
	takeItems   []int64
	invSet      bool
	eventsOut   []EventOut

	// persistent goal-facing state
	swellDir        int32
	swimDir         behavior.Vec3
	chargeAmount    int8
	crossbowCharged bool
	sonicUntil      uint64
	sonicSet        bool
	moveWanted      *behavior.Vec3
	moveWantedSpd   float32

	// persistent extended goal state (sidecar-owned; the
	// snapshot re-seeds what velors persists)
	inventory       []behavior.Item
	pendingEquip    *behavior.Item
	admiring        bool
	admireEnd       uint64
	barterPending   bool
	caravanHead     int64
	caravanTail     int64
	targetLeader    int64
	lovePartner     int64
	loveLeader      bool
	willing         bool
	suspicion       *behavior.Pos
	suspicionTick   uint64
	suspects        map[int64]int
	damagers        map[int64]float32
	hideState       [2]bool
	mingleState     map[int64]behavior.MingleState
	eatCounter      int32
	rollCounter     int32
	spellColor      int32
	dashWanted      bool
	dashRunning     bool
	flameCount      int32
	flyTarget       behavior.Vec3
	airSpeed        float32
	turnSpeed       float32
	lastHurtTick    uint64
	lastDamageAmt   float32
	chasingPlay     bool
	offerTicks      map[int64]int32
	treasureReset   bool
	kineticOn       bool
	discardFriction bool
	boxOverride     *behavior.Box
	fallImmune      bool
	sneaking        bool
	sprinting       bool
	pendingHome     *[3]float64

	// decisionOf output storage: Decision points here
	// instead of allocating a [3]float64 per mob per tick.
	// The reply is encoded before the next tick overwrites.
	moveOut, lookOut, velOut, teleportOut [3]float64
}

func (m *mob) resetIntents() {
	m.look, m.attack, m.shoot = nil, nil, nil
	m.jump, m.panicking, m.yawSet = false, false, false
	m.velSet, m.teleport, m.sittingSet = nil, nil, nil
	m.breed = 0
	m.setBlocks, m.breakBlocks = nil, nil
	m.spawns, m.drops, m.doors = nil, nil, nil
	m.removeSelf, m.heldSet, m.workStamp, m.invSet = false, false, false, false
	m.heldOut, m.effectOut, m.sleepingSet = nil, nil, nil
	m.poiClaim, m.homeSet = nil, nil
	m.armorSet, m.actorEvents, m.takeItems, m.eventsOut = nil, nil, nil, nil
	m.healOut, m.angerDelta, m.rideOut = 0, 0, 0
}

func (m *mob) Nav() behavior.Navigator { return m.navigator }
func (m *mob) SetFlag(n int, on bool) {
	m.setFlag(n, on)
	if n == behavior.FlagSitting {
		v := on
		m.sittingSet = &v
	}
}
func (m *mob) SetPanicking(on bool) { m.panicking = on }
func (m *mob) WalkTargetValue(p behavior.Pos) float32 {
	// Prefer dry solid ground; avoid liquids and hurting blocks.
	e := m.world.gridFor(m.dim).entryAt(p.X, p.Y-1, p.Z)
	if e.flags&(flagWater|flagLava|flagHurts) != 0 {
		return -10
	}
	if e.flags&flagSolid != 0 {
		return 0
	}
	return -5
}
func (m *mob) LookAt(p behavior.Vec3, yawMax, pitchMax float32) {
	cp := p
	m.look = &cp
}
func (m *mob) LookBusy() bool       { return m.look != nil }
func (m *mob) MaxHeadXRot() float32 { return 40 }
func (m *mob) SetTarget(id behavior.ID) {
	if id == behavior.NoID {
		m.target = 0
	} else {
		m.target = int64(id)
	}
}
func (m *mob) LastHurtBy() (behavior.ID, uint64) {
	if m.hurtBy == 0 {
		return behavior.NoID, 0
	}
	return behavior.ID(m.hurtBy), m.tick
}
func (m *mob) ClearLastHurtBy()               { m.hurtBy = 0 }
func (m *mob) LastDamageCause() int           { return -1 }
func (m *mob) PlaySound(int)                  {}
func (m *mob) PlaySoundAt(int, behavior.Vec3) {}
func (m *mob) Event(string, behavior.ID)      {}
func (m *mob) Teleport(p behavior.Vec3) {
	cp := p
	m.teleport = &cp
	m.pos = p
}
func (m *mob) Dwelling() (behavior.Pos, bool, bool) {
	return behavior.Pos{}, false, false
}
func (m *mob) Home() (behavior.Pos, int32, bool) {
	if m.snap.Home == nil {
		return behavior.Pos{}, 0, false
	}
	h := *m.snap.Home
	return posOf(vec(h[0], h[1], h[2])), 0, false
}
func (m *mob) Leash() (behavior.Vec3, float32, bool) {
	return behavior.Vec3{}, 0, false
}
func (m *mob) InLava() bool                   { return m.snap.InLava }
func (m *mob) InWater() bool                  { return m.snap.InWater }
func (m *mob) UnderWater() bool               { return m.snap.UnderWater }
func (m *mob) FloatJump()                     { m.jump = true }
func (m *mob) DismountPassengers()            {}
func (m *mob) WeakenNextJump()                {}
func (m *mob) ClientPredictedVehicle() bool   { return false }
func (m *mob) HeardVibration() (uint64, bool) { return 0, false }
func (m *mob) CanMate(other behavior.Actor) bool {
	return other != nil && other.Type() == m.kind &&
		m.inLove && other.Flag(behavior.FlagInLove)
}
func (m *mob) SetPersistent() {}
func (m *mob) CanSit() bool {
	return m.owner != 0
}
func (m *mob) OnGround() bool { return m.snap.OnGround }
func (m *mob) OnFire() bool   { return m.snap.OnFire }
func (m *mob) Velocity() behavior.Vec3 {
	return m.vel
}
func (m *mob) SetVelocity(v behavior.Vec3) {
	cp := v
	m.velSet = &cp
	m.vel = v
}
func (m *mob) HasEffect(int) bool { return false }
func (m *mob) SetHijackable(bool) {}
func (m *mob) OverWater() bool {
	if m.snap.InWater {
		return true
	}
	g := m.world.gridFor(m.dim)
	p := posOf(m.pos)
	for y := p.Y - 1; y >= p.Y-8; y-- {
		e := g.entryAt(p.X, y, p.Z)
		if e.flags&flagWater != 0 {
			return true
		}
		if e.flags&flagSolid != 0 {
			return false
		}
	}
	return false
}
func (m *mob) NoActionTime() int32  { return 0 }
func (m *mob) ResetFlock()          {}
func (m *mob) LeashStretched() bool { return false }
func (m *mob) SetPersistSit(bool)   {}
func (m *mob) HelmetEmpty() bool    { return true }
func (m *mob) Move(v behavior.Vec3) {
	// Move-control request for this tick (blocks/tick).
	cp := v
	m.velSet = &cp
}
func (m *mob) Speed() float32 {
	// BDS movement attribute scale (~0.23 for a zombie);
	// velors sends blocks/second.
	return float32(m.snap.Speed) / 43.17
}
func (m *mob) UnderwaterSpeed() float32 { return m.Speed() * 0.6 }
func (m *mob) FollowRange() float32 {
	if m.snap.Follow > 0 {
		return float32(m.snap.Follow)
	}
	return 32
}
func (m *mob) PrevRotation() (float32, float32) { return m.pitch, m.yaw }
func (m *mob) SetYaw(y float32) {
	m.yaw = y
	m.yawSet = true
}
func (m *mob) Breathable() bool        { return true }
func (m *mob) AirSupply() int16        { return 300 }
func (m *mob) VerticalCollision() bool { return false }
func (m *mob) MoveWanted() (bool, bool) {
	return m.moveWanted != nil, true
}
func (m *mob) SetMoveWanted(p behavior.Vec3, s float32) {
	cp := p
	m.moveWanted = &cp
	m.moveWantedSpd = s
	m.navigator.MoveTo(p, s)
}
func (m *mob) ClearMoveWanted() {
	m.moveWanted = nil
	m.navigator.Stop()
}

// Targeter
func (m *mob) RuntimeID() uint64 { return uint64(m.id) }
func (m *mob) CanSee(a behavior.Actor) bool {
	if a == nil || a.Dimension() != m.dim {
		return false
	}
	return m.world.ClearLine(m.Eyes(), a.Eyes())
}
func (m *mob) CanAttack(a behavior.Actor) bool {
	return a != nil && a.Alive() && a.Targetable() &&
		a.Dimension() == m.dim
}
func (m *mob) PlayersTargetable() bool { return true }

// Attacker
func (m *mob) HasAttack() bool { return true }
func (m *mob) Slot(slot int) behavior.Item {
	if slot == behavior.SlotOffhand {
		return m.AdmiredItem()
	}
	if m.held == "" {
		return behavior.Item{}
	}
	return behavior.Item{Name: m.held, Count: 1}
}
func (m *mob) Difficulty() int                      { return m.world.difficulty }
func (m *mob) Ignite(id behavior.ID, seconds int32) {}
func (m *mob) Swing() {
	m.actorEvents = append(m.actorEvents, 4)
}
func (m *mob) Attack(a behavior.Actor, then behavior.AttackResult) {
	if a == nil {
		return
	}
	m.attack = &AttackOut{Target: int64(a.ID()), Cause: "melee",
		Knockback: 0.4}
	if then != nil {
		// The hit is applied by velors this same tick; the
		// goal only needs hit=true to run its on-attack
		// bookkeeping. Killed is unknown until velors
		// applies damage, so report false (honest limit).
		then.AttackResult(a.ID(), true, false)
	}
}

// Ranged
func (m *mob) Crossbow() (bool, bool) {
	// Charged state is sidecar-owned: Charged()/LoadCharge
	// used to hardcode false, so pillager/piglin crossbows
	// charged forever and never fired (probe: 0 shots).
	return strings.Contains(m.held, "crossbow"),
		m.crossbowCharged
}
func (m *mob) UnchargeCrossbow()      { m.crossbowCharged = false }
func (m *mob) ChargeAmount() int8     { return m.chargeAmount }
func (m *mob) SetChargeAmount(v int8) { m.chargeAmount = v }
func (m *mob) Shoot() {
	if m.target != 0 {
		m.shoot = &ShootOut{Target: m.target, Power: 1}
	}
}
func (m *mob) RestartAngry() {}
func (m *mob) RangedAttack(t behavior.Actor, power float32) {
	if t == nil {
		return
	}
	m.shoot = &ShootOut{Target: int64(t.ID()),
		Power: float64(power)}
}

// Firer (blaze/ghast fire_at_target)
func (m *mob) SpawnProjectile(def string, from, dir behavior.Vec3) {
	f := [3]float64{float64(from.X), float64(from.Y), float64(from.Z)}
	d := [3]float64{float64(dir.X), float64(dir.Y), float64(dir.Z)}
	m.shoot = &ShootOut{Target: m.target, Power: 1, Def: def,
		From: &f, Dir: &d}
}

// MoveController + Knocker
func (m *mob) MoveControl() (float32, bool) { return 30, true }
func (m *mob) SetBodyYaw(yaw float32) {
	m.yaw = yaw
	m.yawSet = true
}
func (m *mob) Knockback(t behavior.Actor, k behavior.Knockback) {
	if t == nil {
		return
	}
	if m.attack == nil {
		m.attack = &AttackOut{Target: int64(t.ID()),
			Cause: "melee"}
	}
	m.attack.Knockback = float64(k.Power)
}

// Creeper
func (m *mob) SwellDir() int32     { return m.swellDir }
func (m *mob) SetSwellDir(d int32) { m.swellDir = d }

// GuardianAttacker
func (m *mob) AttackDamage() (float32, float32, bool) {
	return 4, 9, true
}
func (m *mob) HurtBy(a behavior.Actor, cause int, damage float32,
	ignoreCooldown bool) {
	if a == nil {
		return
	}
	d := float64(damage)
	m.attack = &AttackOut{Target: int64(a.ID()), Damage: &d,
		Cause: "magic"}
}
func (m *mob) EntityEvent(int) {}
func (m *mob) ResetAttack()    {}

// SonicBoomer (warden)
func (m *mob) SonicHit(a behavior.Actor, damage float32) {
	if a == nil {
		return
	}
	d := float64(damage)
	m.attack = &AttackOut{Target: int64(a.ID()), Damage: &d,
		Cause: "sonic_boom", Knockback: 2.5}
}
func (m *mob) SonicCooldown() (uint64, bool) {
	return m.sonicUntil, m.sonicSet
}
func (m *mob) SetSonicCooldown(until uint64) {
	m.sonicUntil, m.sonicSet = until, true
}
func (m *mob) LevelEventXYZ(int32, behavior.Vec3) {}

// Rammer (goat)
func (m *mob) HasLookControl() bool { return true }
func (m *mob) ResetLook()           { m.look = nil }
func (m *mob) RamHit(a behavior.Actor) {
	if a == nil {
		return
	}
	d := 2.0
	m.attack = &AttackOut{Target: int64(a.ID()), Damage: &d,
		Cause: "ram", Knockback: 1.5}
}
func (m *mob) RamBlockAhead(behavior.Vec3) {}
func (m *mob) RamImpact(behavior.Vec3)     {}
func (m *mob) RamReset()                   {}

// Swooper (phantom)
func (m *mob) HorizontalCollision() bool { return false }
func (m *mob) WasHurt() bool             { return m.hurtBy != 0 }

// Slime
func (m *mob) MoveTurn() (float32, bool) { return 30, true }
func (m *mob) KeepMoving(speed float32) {
	if m.moveWanted != nil {
		m.navigator.MoveTo(*m.moveWanted, speed)
	}
}
func (m *mob) HasJumpControl() bool { return true }
func (m *mob) LookYaw(yaw, speed float32) bool {
	m.yaw = yaw
	m.yawSet = true
	return true
}
func (m *mob) Yaw() float32 { return m.yaw }

// Squid
func (m *mob) SwimDir() behavior.Vec3     { return m.swimDir }
func (m *mob) SetSwimDir(v behavior.Vec3) { m.swimDir = v }
func (m *mob) Collided() bool             { return false }

// Breeder
func (m *mob) Breed(partner behavior.Actor) {
	if partner != nil {
		m.breed = int64(partner.ID())
	}
}

// ---- world over the tick snapshot + cached block grids ----

type world struct {
	r           *rng
	tick        uint64
	day         bool
	difficulty  int
	peaceful    bool
	mobGriefing bool
	rain        float64
	actors      map[int64]*actor
	players     []*actor
	grids       map[int]*grid
	raidDims    map[int]bool
	// Per-tick scratch, cleared and reused instead of
	// reallocated every tick.
	views   map[int64]*actor
	seen    map[int64]bool
	gridRaw []byte
	current *mob // mob whose selector is ticking (intent routing)
}

func (w *world) gridFor(dim int) *grid { return w.grids[dim] }

func (w *world) Random() behavior.Random       { return w.r }
func (w *world) IRandom() behavior.Random      { return w.r }
func (w *world) ThreadRandom() behavior.Random { return w.r }
func (w *world) CurrentTick() uint64           { return w.tick }
func (w *world) Actor(id behavior.ID) behavior.Actor {
	if a, ok := w.actors[int64(id)]; ok {
		return a
	}
	return nil
}
func (w *world) Entities(dst []behavior.Actor, self behavior.ID,
	b behavior.Box) []behavior.Actor {
	for _, a := range w.actors {
		if behavior.ID(a.id) == self {
			continue
		}
		if w.current != nil && a.dim != w.current.dim {
			continue
		}
		ab := a.Box()
		if ab.Max.X < b.Min.X || ab.Min.X > b.Max.X ||
			ab.Max.Y < b.Min.Y || ab.Min.Y > b.Max.Y ||
			ab.Max.Z < b.Min.Z || ab.Min.Z > b.Max.Z {
			continue
		}
		dst = append(dst, a)
	}
	return dst
}
func (w *world) Players(dst []behavior.Actor) []behavior.Actor {
	for _, p := range w.players {
		if w.current != nil && p.dim != w.current.dim {
			continue
		}
		dst = append(dst, p)
	}
	return dst
}
func (w *world) DefaultGameMode() int { return behavior.GameModeSurvival }
func (w *world) Peaceful() bool       { return w.peaceful }
func (w *world) Brightness(p behavior.Pos) float32 {
	if w.day {
		return 1
	}
	return 0.2
}

func blockFromEntry(e paletteEntry) behavior.Block {
	b := behavior.Block{Name: e.name, Material: path.Material(1)}
	switch {
	case e.flags&flagWater != 0:
		b.Material = path.MaterialWater
		b.Liquid = true
	case e.flags&flagLava != 0:
		b.Material = path.MaterialLava
		b.Liquid = true
	case e.name == "minecraft:air" || e.flags == 0 &&
		strings.HasSuffix(e.name, "_air"):
		b.Material = path.MaterialAir
	}
	if e.flags&flagSolid != 0 {
		b.Ground = true
		b.Solid = true
		b.HasCollision = true
		b.BlocksMotion = true
		b.BlockSolid = true
		b.ShapeTop = 1
		b.ShapeHeight = 1
		if e.flags&flagSlab != 0 {
			b.Slab = true
			b.ShapeTop = 0.5
			b.ShapeHeight = 0.5
		}
		if e.flags&flagStairs != 0 {
			b.Stairs = true
		}
		if e.flags&flagTrapdoor != 0 {
			b.Trapdoor = true
		}
		if e.flags&flagFence != 0 {
			b.Fence = true
			b.ShapeTop = 1.5
			b.ShapeHeight = 1.5
		}
		if e.flags&flagLeaves != 0 {
			b.Tree = true
		}
	}
	return b
}

func (w *world) curDim() int {
	if w.current != nil {
		return w.current.dim
	}
	return 0
}

func (w *world) Block(p behavior.Pos) behavior.Block {
	return blockFromEntry(w.gridFor(w.curDim()).entryAt(p.X, p.Y, p.Z))
}
func (w *world) LiquidMaterial(p behavior.Pos) path.Material {
	e := w.gridFor(w.curDim()).entryAt(p.X, p.Y, p.Z)
	switch {
	case e.flags&flagWater != 0:
		return path.MaterialWater
	case e.flags&flagLava != 0:
		return path.MaterialLava
	default:
		return path.MaterialAir
	}
}
func (w *world) LiquidBlock(p behavior.Pos) behavior.Block {
	return w.Block(p)
}

// ClearLine/Clip: voxel walk over the grid, solid blocks hit.
func (w *world) Clip(a, b behavior.Vec3) (behavior.Vec3, bool) {
	g := w.gridFor(w.curDim())
	dx, dy, dz := float64(b.X-a.X), float64(b.Y-a.Y), float64(b.Z-a.Z)
	length := math.Sqrt(dx*dx + dy*dy + dz*dz)
	if length < 0.001 {
		return b, false
	}
	steps := int(length * 4)
	for i := 1; i < steps; i++ {
		t := float64(i) / float64(steps)
		p := behavior.Vec3{
			X: a.X + float32(dx*t),
			Y: a.Y + float32(dy*t),
			Z: a.Z + float32(dz*t),
		}
		bp := posOf(p)
		if g.entryAt(bp.X, bp.Y, bp.Z).flags&flagSolid != 0 {
			return p, true
		}
	}
	return b, false
}
func (w *world) ClearLine(a, b behavior.Vec3) bool {
	_, hit := w.Clip(a, b)
	return !hit
}
func (w *world) IsDay() bool           { return w.day }
func (w *world) RainLevel() float32    { return float32(w.rain) }
func (w *world) ThunderLevel() float32 { return 0 }
func (w *world) AboveTopSolid(x, z int32) int32 {
	return w.gridFor(w.curDim()).topSolid(x, z)
}
func (w *world) AboveTopSolidAt(p behavior.Pos) int32 {
	g := w.gridFor(w.curDim())
	for y := p.Y; y >= g.origin[1]; y-- {
		if g.entryAt(p.X, y, p.Z).flags&flagSolid != 0 {
			return y + 1
		}
	}
	return w.AboveTopSolid(p.X, p.Z)
}
func (w *world) MaxHeight() int32 { return 320 }
func (w *world) MinHeight() int32 { return -64 }
func (w *world) SkyVisible(p behavior.Pos) bool {
	return p.Y >= w.AboveTopSolid(p.X, p.Z)
}
func (w *world) BoxHasLiquid(b behavior.Box) bool {
	g := w.gridFor(w.curDim())
	for x := int32(math.Floor(float64(b.Min.X))); x <= int32(math.Floor(float64(b.Max.X))); x++ {
		for y := int32(math.Floor(float64(b.Min.Y))); y <= int32(math.Floor(float64(b.Max.Y))); y++ {
			for z := int32(math.Floor(float64(b.Min.Z))); z <= int32(math.Floor(float64(b.Max.Z))); z++ {
				if g.entryAt(x, y, z).flags&(flagWater|flagLava) != 0 {
					return true
				}
			}
		}
	}
	return false
}
func (w *world) BoxCollides(b behavior.Box) bool {
	g := w.gridFor(w.curDim())
	for x := int32(math.Floor(float64(b.Min.X))); x <= int32(math.Floor(float64(b.Max.X))); x++ {
		for y := int32(math.Floor(float64(b.Min.Y))); y <= int32(math.Floor(float64(b.Max.Y))); y++ {
			for z := int32(math.Floor(float64(b.Min.Z))); z <= int32(math.Floor(float64(b.Max.Z))); z++ {
				if g.entryAt(x, y, z).flags&flagSolid != 0 {
					return true
				}
			}
		}
	}
	return false
}
func (w *world) HeightMap(x, z int32) int32 {
	return w.AboveTopSolid(x, z) - 1
}
func (w *world) MobGriefing() bool                       { return w.mobGriefing }
func (w *world) LevelEvent(int32, behavior.Vec3, string) {}
func (w *world) BreakBlock(p behavior.Pos, by behavior.ID) {
	if w.current != nil && int64(by) == w.current.id {
		w.current.breakBlocks = append(w.current.breakBlocks,
			BlockOut{Dim: w.current.dim, Pos: [3]int32{p.X, p.Y, p.Z}})
	}
}
func (w *world) Passable(p behavior.Pos, by behavior.ID) bool {
	e := w.gridFor(w.curDim()).entryAt(p.X, p.Y, p.Z)
	if e.flags&flagDoor != 0 || e.flags&flagGate != 0 ||
		e.flags&flagTrapdoor != 0 {
		return e.flags&flagOpen != 0
	}
	return e.flags&flagSolid == 0
}
func (w *world) Particle(string, behavior.Vec3) {}
func (w *world) SeaLevel() int32                { return 63 }
func (w *world) BuiltOver(behavior.Pos) bool    { return false }
func (w *world) BlockState(p behavior.Pos, state string) (int32, bool) {
	if state == "open_bit" {
		e := w.gridFor(w.curDim()).entryAt(p.X, p.Y, p.Z)
		if e.flags&flagOpen != 0 {
			return 1, true
		}
		return 0, true
	}
	return 0, false
}
func (w *world) ChestOpen(behavior.Pos) bool { return false }
func (w *world) SetBlock(p behavior.Pos, b behavior.PlacedBlock,
	by behavior.ID) {
	if w.current != nil && int64(by) == w.current.id && b.Name != "" {
		w.current.setBlocks = append(w.current.setBlocks,
			BlockOut{Dim: w.current.dim,
				Pos: [3]int32{p.X, p.Y, p.Z}, Name: b.Name})
	}
}
func (w *world) GriefAllowed(behavior.Pos, behavior.ID) bool {
	return w.mobGriefing
}
func (w *world) BaseGameAtLeast(int, int, int) bool { return true }
func (w *world) SetMobTarget(id, target behavior.ID) {
	if a, ok := w.actors[int64(id)]; ok {
		a.target = int64(target)
	}
}
func (w *world) MobEvent(behavior.ID, string, behavior.ID) {}

// ---- path.World over the same grid (Bedrock pathfinder) ----

type pathWorld struct {
	g     *grid
	infos map[path.Block]*path.BlockInfo
}

func newPathWorld(g *grid) *pathWorld {
	pw := &pathWorld{g: g, infos: map[path.Block]*path.BlockInfo{}}
	if g == nil {
		return pw
	}
	for i, e := range g.palette {
		info := &path.BlockInfo{Kind: path.KindOther,
			Material: path.Material(1)}
		switch {
		case e.flags&flagWater != 0:
			info.Kind = path.KindWater
			info.Material = path.MaterialWater
		case e.flags&flagLava != 0:
			info.Material = path.MaterialLava
		case e.name == "minecraft:air" ||
			strings.HasSuffix(e.name, "_air"):
			info.Kind = path.KindAir
			info.Material = path.MaterialAir
		}
		if e.flags&flagSolid != 0 {
			info.Solid = true
			info.SolidBlocking = true
			info.MaterialSolid = true
		}
		if e.flags&flagStairs != 0 {
			info.Props |= path.PropStairs
		}
		if e.flags&flagSlab != 0 {
			info.Props |= path.PropSlab
		}
		if e.flags&flagFence != 0 {
			info.Props |= path.PropFence
		}
		if e.flags&flagGate != 0 {
			info.Props |= path.PropFenceGate
		}
		if e.flags&flagDoor != 0 {
			info.Props |= path.PropDoor
			if strings.Contains(e.name, "iron_door") {
				info.Kind = path.KindIronDoor
			}
		}
		if e.flags&flagTrapdoor != 0 {
			info.Props |= path.PropTrapdoor
		}
		if e.flags&flagLeaves != 0 {
			info.Props |= path.PropLeaves
		}
		if e.flags&flagHurts != 0 {
			info.Props |= path.PropHurts
		}
		if e.flags&flagOpen != 0 {
			info.Open = true
		}
		short := shortKind(e.name)
		switch short {
		case "magma", "magma_block":
			info.Kind = path.KindMagma
		case "campfire", "soul_campfire":
			info.Kind = path.KindCampfire
		case "honey_block":
			info.Kind = path.KindHoney
		case "powder_snow":
			info.Kind = path.KindPowderSnow
		case "scaffolding":
			info.Kind = path.KindScaffolding
		case "chest", "trapped_chest", "ender_chest":
			info.Kind = path.KindChest
		}
		pw.infos[path.Block(i+1)] = info
	}
	return pw
}

var airInfo = &path.BlockInfo{Kind: path.KindAir,
	Material: path.MaterialAir}

func (pw *pathWorld) Block(p path.Pos) path.Block {
	if pw.g == nil {
		return 0
	}
	lx, ly, lz := p.X-pw.g.origin[0], p.Y-pw.g.origin[1],
		p.Z-pw.g.origin[2]
	if lx < 0 || ly < 0 || lz < 0 ||
		int(lx) >= pw.g.size[0] || int(ly) >= pw.g.size[1] ||
		int(lz) >= pw.g.size[2] {
		return 0
	}
	idx := pw.g.cells[((int(ly)*pw.g.size[2])+int(lz))*pw.g.size[0]+int(lx)]
	return path.Block(idx + 1)
}
func (pw *pathWorld) Liquid(p path.Pos) path.Block {
	b := pw.Block(p)
	if info := pw.Info(b); info.Material == path.MaterialWater ||
		info.Material == path.MaterialLava {
		return b
	}
	return 0
}
func (pw *pathWorld) Info(b path.Block) *path.BlockInfo {
	if info, ok := pw.infos[b]; ok {
		return info
	}
	return airInfo
}
func (pw *pathWorld) CollisionBox(b path.Block, p path.Pos) path.Box {
	info := pw.Info(b)
	if !info.Solid {
		return path.Box{}
	}
	top := float32(1)
	if info.Props&path.PropSlab != 0 {
		top = 0.5
	}
	if info.Props&path.PropFence != 0 {
		top = 1.5
	}
	return path.Box{
		Min: path.Vec3{X: float32(p.X), Y: float32(p.Y), Z: float32(p.Z)},
		Max: path.Vec3{X: float32(p.X) + 1, Y: float32(p.Y) + top,
			Z: float32(p.Z) + 1},
	}
}
func (pw *pathWorld) MinY() int32 { return -64 }
func (pw *pathWorld) Pathable(b path.Block, from, to path.Pos) bool {
	info := pw.Info(b)
	if info.Props&path.PropDoor != 0 ||
		info.Props&path.PropFenceGate != 0 ||
		info.Props&path.PropTrapdoor != 0 {
		return info.Open
	}
	return !info.SolidBlocking
}

// ---- navigator: Bedrock pathfinder over the grid ----

type nav struct {
	owner     *mob
	finder    *path.Finder
	dest      *behavior.Vec3
	speed     float32
	points    []path.Point
	index     int
	stopped   bool
	flags     uint32
	endOffset behavior.Vec3
	lastReach float32
}

func (n *nav) settings() *path.Settings {
	m := n.owner
	s := &path.Settings{
		Box:         m.Box(),
		Width:       m.width,
		Height:      m.height,
		Pos:         m.pos,
		MinY:        -64,
		StepHeight:  1.2,
		InWater:     m.snap.InWater,
		InLava:      m.snap.InLava,
		MobGriefing: m.world.mobGriefing,
	}
	kind := shortKind(m.kind)
	switch kind {
	case "zombie", "husk", "drowned", "zombie_villager",
		"vindicator", "ravager":
		s.DoorBreaker = true
	}
	switch {
	case m.snap.Flies:
		s.Fly = true
	case m.snap.Behavior == "swim" || kind == "dolphin" ||
		kind == "axolotl" || kind == "turtle" ||
		kind == "guardian" || kind == "elder_guardian":
		s.Swim = true
		s.Walk = true
		s.PathFromAir = true
	default:
		s.Walk = true
	}
	return s
}

func (n *nav) pathFlags() path.Flags {
	f := path.FlagCanPassDoors | path.FlagCanJump
	kind := shortKind(n.owner.kind)
	switch kind {
	case "villager", "wandering_trader", "piglin":
		f |= path.FlagCanOpenDoors
	}
	if n.owner.snap.Behavior != "swim" {
		f |= path.FlagAvoidWater
	}
	f |= path.FlagAvoidDamage | path.FlagPathOverWater
	return f
}

func (n *nav) findPath(to behavior.Vec3) *path.Path {
	m := n.owner
	pw := newPathWorld(m.world.gridFor(m.dim))
	return n.finder.FindPath(pw, n.settings(), n.pathFlags(),
		to, m.FollowRange())
}

func (n *nav) MoveTo(p behavior.Vec3, speed float32) bool {
	found := n.findPath(p)
	if found == nil || len(found.Points) == 0 {
		// No path over the grid (target outside it or
		// unreachable): report failure like BDS navigation
		// instead of steering blind through walls. The one
		// exception is a flier/swimmer, whose goals expect
		// direct steering.
		if n.owner.snap.Flies || n.owner.snap.Behavior == "swim" {
			cp := p
			n.dest, n.speed, n.points, n.index, n.stopped =
				&cp, speed, nil, 0, false
			return true
		}
		return false
	}
	cp := p
	n.dest, n.speed = &cp, speed
	n.points, n.index, n.stopped = found.Points, 0, false
	return true
}
func (n *nav) MoveToActor(a behavior.Actor, speed float32) bool {
	if a == nil {
		return false
	}
	return n.MoveTo(a.Pos(), speed)
}
func (n *nav) PathTo(a behavior.Actor) (behavior.Pos, bool) {
	if a == nil {
		return behavior.Pos{}, false
	}
	return n.PathToPoint(a.Pos())
}
func (n *nav) PathToStatus(a behavior.Actor) (bool, bool) {
	if a == nil {
		return false, false
	}
	found := n.findPath(a.Pos())
	if found == nil || len(found.Points) == 0 {
		return false, false
	}
	return true, found.Status == path.StatusComplete
}
func (n *nav) CanPathTo(p behavior.Vec3) bool {
	found := n.findPath(p)
	return found != nil && len(found.Points) > 0 &&
		found.Status == path.StatusComplete
}
func (n *nav) PathEnd() (behavior.Pos, bool) {
	if len(n.points) > 0 {
		return n.points[len(n.points)-1].Pos, true
	}
	if n.dest == nil {
		return behavior.Pos{}, false
	}
	return posOf(*n.dest), true
}
func (n *nav) PathStart() (behavior.Pos, bool) {
	if len(n.points) == 0 {
		return behavior.Pos{}, false
	}
	return n.points[0].Pos, true
}
func (n *nav) Held() bool { return n.dest != nil && !n.stopped }
func (n *nav) PathToPoint(p behavior.Vec3) (behavior.Pos, bool) {
	found := n.findPath(p)
	if found == nil || len(found.Points) == 0 {
		return behavior.Pos{}, false
	}
	return found.Points[len(found.Points)-1].Pos, true
}
func (n *nav) SetEndOffset(o behavior.Vec3) { n.endOffset = o }
func (n *nav) SetLastNodeReach(d2 float32)  { n.lastReach = d2 }
func (n *nav) Done() bool {
	return n.stopped || n.dest == nil ||
		(len(n.points) > 0 && n.index >= len(n.points))
}
func (n *nav) Stop() {
	n.stopped = true
	n.speed = 1
}
func (n *nav) Flags() uint32     { return n.flags }
func (n *nav) SetFlags(f uint32) { n.flags = f }
func (n *nav) SetSpeed(s float32) {
	if s > 0 {
		n.speed = s
	}
}

// waypoint is the next path node to steer to this tick, or nil
// when navigation is done/stopped. Advancing past reached
// nodes is move-control execution; the path itself is Bedrock's.
func (n *nav) waypoint() *behavior.Vec3 {
	if n.stopped || n.dest == nil {
		return nil
	}
	if len(n.points) == 0 {
		return n.dest
	}
	pos := n.owner.pos
	for n.index < len(n.points) {
		p := n.points[n.index].Pos
		wp := behavior.Vec3{X: float32(p.X) + 0.5,
			Y: float32(p.Y), Z: float32(p.Z) + 0.5}
		dx, dz := float64(wp.X-pos.X), float64(wp.Z-pos.Z)
		dy := math.Abs(float64(wp.Y - pos.Y))
		if dx*dx+dz*dz < 0.36 && dy < 1.2 {
			n.index++
			continue
		}
		return &wp
	}
	return nil
}

// ---- goal sets per species ----
//
// Built from Bedrock goal constructors with BDS defaults, chosen
// by velors' category/behavior classification plus species
// specials. This is not yet definition-driven (vanilla entity
// JSON component groups): priorities/configs are the BDS
// defaults, and goals needing state the snapshot does not
// carry (villager POI/jobs, piglin barter items, warden
// vibration anger, evoker spells, dragon phase machine) are
// not enabled -- see README coverage table.

func filterKinds(kinds ...string) behavior.Filter {
	return func(_ behavior.Mob, o behavior.Actor) bool {
		if o == nil {
			return false
		}
		for _, k := range kinds {
			if o.Type() == "minecraft:"+k {
				return true
			}
		}
		return false
	}
}

func filterPlayer(_ behavior.Mob, o behavior.Actor) bool {
	return o != nil && o.IsPlayer() && o.Targetable()
}

// rangedCfg fills the species values DefaultRangedAttack leaves
// zero. With AttackRadius 0 the goal's interval divides by the
// radius, the timer never reaches the burst, and the mob never
// shoots (skeleton reproduced: 0 shots in 200 ticks at 10
// blocks). Vanilla Bedrock skeleton family: attack_radius 16,
// one shot every 2 s (1 s on hard; bogged slower). Other ranged
// species get the same non-zero radius so none is inert.
func rangedCfg(w *world, kind string) behavior.RangedAttackConfig {
	cfg := behavior.DefaultRangedAttack()
	cfg.AttackRadius = 16
	cfg.AttackIntervalMin = 20
	cfg.AttackIntervalMax = 40
	switch kind {
	case "skeleton", "stray":
		if w.difficulty >= 3 {
			cfg.AttackIntervalMin, cfg.AttackIntervalMax = 20, 20
		} else {
			cfg.AttackIntervalMin, cfg.AttackIntervalMax = 40, 40
		}
	case "bogged":
		if w.difficulty >= 3 {
			cfg.AttackIntervalMin, cfg.AttackIntervalMax = 50, 50
		} else {
			cfg.AttackIntervalMin, cfg.AttackIntervalMax = 70, 70
		}
	case "witch":
		cfg.AttackRadius = 10
	}
	return cfg
}

// hostileAcquireRange is the vanilla Bedrock target-acquisition
// distance. Zombie family declares max_dist 35 but no
// follow_range, so the Bedrock default follow_range 16 caps
// real pursuit; acquiring at 32 made zombies come from far
// beyond vanilla. Skeleton family likewise acquires at 16.
func hostileAcquireRange(kind string) float32 {
	switch kind {
	case "zombie", "husk", "zombie_villager",
		"skeleton", "stray", "bogged":
		return 16
	}
	return 32
}

func nearestCfg(w *world, m *mob, maxDist float32,
	filters ...behavior.Filter) behavior.NearestAttackableConfig {
	cfg := behavior.DefaultNearestAttackable()
	cfg.ScanInterval = 10
	for _, f := range filters {
		cfg.EntityTypes = append(cfg.EntityTypes,
			behavior.EntityType{Filters: f, MaxDist: maxDist,
				MaxHeight: -1, MustSee: true, MustSeeForget: 60})
	}
	return cfg
}

var temptFoods = map[string][]string{
	"pig": {"carrot", "potato", "beetroot"},
	"cow": {"wheat"}, "mooshroom": {"wheat"}, "sheep": {"wheat"},
	"chicken": {"wheat_seeds", "beetroot_seeds", "melon_seeds",
		"pumpkin_seeds", "torchflower_seeds"},
	"rabbit": {"carrot", "golden_carrot", "dandelion"},
	"horse":  {"golden_carrot", "golden_apple"},
	"donkey": {"golden_carrot", "golden_apple"},
	"mule":   {"golden_carrot", "golden_apple"},
	"llama":  {"wheat", "hay_block"}, "trader_llama": {"wheat", "hay_block"},
	"cat": {"cod", "salmon"}, "ocelot": {"cod", "salmon"},
	"wolf": {"bone"}, "fox": {"sweet_berries", "glow_berries"},
	"bee": {"dandelion", "poppy", "blue_orchid", "allium",
		"azure_bluet", "red_tulip", "orange_tulip", "white_tulip",
		"pink_tulip", "oxeye_daisy", "cornflower", "lily_of_the_valley",
		"sunflower", "lilac", "rose_bush", "peony"},
	"parrot": {"wheat_seeds", "beetroot_seeds", "melon_seeds",
		"pumpkin_seeds", "torchflower_seeds"},
	"panda": {"bamboo"}, "goat": {"wheat"}, "frog": {"slime_ball"},
	"axolotl": {"tropical_fish_bucket"}, "camel": {"cactus"},
	"turtle": {"seagrass"}, "strider": {"warped_fungus"},
	"armadillo": {"spider_eye"}, "sniffer": {"torchflower_seeds"},
}

func buildGoals(w *world, m *mob) *goal.Selector {
	var sel goal.Selector
	kind := shortKind(m.kind)
	cat := m.snap.Category
	beh := m.snap.Behavior
	held := m.held
	add := func(prio int32, g goal.Goal) { sel.Add(prio, g) }

	land := !m.snap.Flies && beh != "swim"
	if land {
		add(0, behavior.NewFloat(w, m, behavior.DefaultFloat()))
	}

	// Target goals.
	switch {
	case kind == "creeper":
		add(1, behavior.NewNearestAttackable(w, m,
			nearestCfg(w, m, 16, filterPlayer)))
	case kind == "spider" || kind == "cave_spider":
		// Neutral in daylight: only hunt at night.
		add(1, behavior.NewNearestAttackable(w, m,
			nearestCfg(w, m, 16,
				func(_ behavior.Mob, o behavior.Actor) bool {
					return !w.day && filterPlayer(nil, o)
				})))
		add(2, behavior.NewHurtBy(w, m, behavior.DefaultHurtBy()))
	case kind == "enderman":
		// Hunts players who stare at it (look-direction test
		// over the snapshot yaw/pitch), plus hurt-by.
		add(1, behavior.NewNearestAttackable(w, m,
			nearestCfg(w, m, 64,
				func(self behavior.Mob, o behavior.Actor) bool {
					if !filterPlayer(nil, o) {
						return false
					}
					pitch, yaw := o.HeadRotation()
					_ = pitch
					to := math.Atan2(
						float64(self.Pos().X-o.Pos().X),
						float64(self.Pos().Z-o.Pos().Z)) * 180 / math.Pi
					diff := math.Mod(float64(yaw)-to+540, 360) - 180
					return math.Abs(diff) < 12
				})))
		add(2, behavior.NewHurtBy(w, m, behavior.DefaultHurtBy()))
	case kind == "iron_golem":
		add(1, behavior.NewNearestAttackable(w, m,
			nearestCfg(w, m, 16,
				func(_ behavior.Mob, o behavior.Actor) bool {
					return o != nil && o.Monster()
				})))
		add(2, behavior.NewHurtBy(w, m, behavior.DefaultHurtBy()))
	case kind == "snow_golem":
		add(1, behavior.NewNearestAttackable(w, m,
			nearestCfg(w, m, 16,
				func(_ behavior.Mob, o behavior.Actor) bool {
					return o != nil && o.Monster()
				})))
	case kind == "wolf" || kind == "cat":
		add(1, behavior.NewOwnerHurtBy(w, m))
		add(2, behavior.NewOwnerHurt(w, m))
		add(3, behavior.NewHurtBy(w, m, behavior.DefaultHurtBy()))
	case kind == "ravager" || kind == "hoglin" || kind == "zoglin":
		add(1, behavior.NewNearestPrioritized(w, m,
			nearestCfg(w, m, 32, filterPlayer,
				filterKinds("villager", "wandering_trader",
					"iron_golem"))))
		add(2, behavior.NewHurtBy(w, m, behavior.DefaultHurtBy()))
	case cat == "hostile":
		filters := []behavior.Filter{filterPlayer}
		switch kind {
		case "zombie", "husk", "drowned", "zombie_villager",
			"vindicator", "pillager", "evocation_illager",
			"illusioner", "ravager", "vex", "witch":
			filters = append(filters,
				filterKinds("villager", "wandering_trader",
					"iron_golem"))
		case "skeleton", "stray", "bogged":
			filters = append(filters,
				filterKinds("wolf", "iron_golem"))
		}
		add(1, behavior.NewNearestAttackable(w, m,
			nearestCfg(w, m, hostileAcquireRange(kind), filters...)))
		add(2, behavior.NewHurtBy(w, m, behavior.DefaultHurtBy()))
	case cat == "neutral":
		add(1, behavior.NewHurtBy(w, m, behavior.DefaultHurtBy()))
		if kind == "piglin" || kind == "piglin_brute" {
			// Gold-armour exemption: armour piece names
			// travel in the snapshot, so a player wearing
			// any gold piece is not hunted (vanilla).
			add(2, behavior.NewNearestAttackable(w, m,
				nearestCfg(w, m, 16,
					func(_ behavior.Mob, o behavior.Actor) bool {
						if !filterPlayer(nil, o) {
							return false
						}
						if a, ok := o.(*actor); ok {
							for _, piece := range a.armor {
								if isGoldItem(piece) {
									return false
								}
							}
						}
						return true
					})))
		}
		if kind == "bee" || kind == "dolphin" {
			// Anger-driven: hurt-by above is the trigger.
		}
	}

	// Combat / species action goals.
	rangedHeld := strings.Contains(held, "bow") ||
		strings.Contains(held, "crossbow") ||
		strings.Contains(held, "trident")
	switch {
	case kind == "creeper":
		// Vanilla JSON distances, not BDS constructor
		// defaults (10/2): at start_distance 10 the swell
		// goal stopped navigation and blocked melee from
		// 10 blocks out, so the creeper never closed in
		// and never swelled (probe: stuck at 10 blocks).
		cfg := behavior.DefaultSwell()
		cfg.StartDistance = 2.5
		cfg.StopDistance = 2.5
		add(2, behavior.NewSwell(w, m, cfg))
		// Vanilla creeper also carries melee_attack: without
		// an approach goal it only strolled and never closed
		// to swell range (probe: 40/300 move ticks, no reach).
		add(4, behavior.NewMelee(w, m, behavior.DefaultMelee()))
		avoid := behavior.DefaultAvoid()
		avoid.Types = []behavior.AvoidType{
			{Filters: filterKinds("cat", "ocelot"),
				WalkSpeed: 1, SprintSpeed: 1.2}}
		add(3, behavior.NewAvoid(w, m, avoid))
	case kind == "slime" || kind == "magma_cube":
		add(2, behavior.NewSlimeFloat(w, m,
			behavior.DefaultSlimeFloat()))
		add(3, behavior.NewSlimeAttack(w, m,
			behavior.DefaultSlimeAttack()))
		add(4, behavior.NewSlimeRandomDirection(w, m,
			behavior.DefaultSlimeRandomDirection()))
		add(5, behavior.NewSlimeKeepOnJumping(w, m,
			behavior.DefaultSlimeKeepOnJumping()))
	case kind == "squid" || kind == "glow_squid":
		add(1, behavior.NewSquidFlee(w, m))
		add(2, behavior.NewSquidDive(w, m))
		add(3, behavior.NewSquidMoveAwayFromGround(w, m))
		add(4, behavior.NewSquidOutOfWater(w, m))
		add(5, behavior.NewSquidIdle(w, m))
	case kind == "guardian" || kind == "elder_guardian":
		add(3, behavior.NewGuardianAttack(w, m,
			behavior.DefaultGuardianAttack()))
	case kind == "warden":
		add(3, behavior.NewSonicBoom(w, m,
			behavior.DefaultSonicBoom()))
		add(4, behavior.NewMelee(w, m, behavior.DefaultMelee()))
	case kind == "phantom":
		add(3, behavior.NewSwoopAttack(w, m,
			behavior.DefaultSwoopAttack()))
	case kind == "goat":
		add(3, behavior.NewRamAttack(w, m,
			behavior.DefaultRamAttack()))
		add(4, behavior.NewMelee(w, m, behavior.DefaultMelee()))
	case kind == "blaze" || kind == "ghast":
		add(3, behavior.NewFireAtTarget(w, m,
			behavior.DefaultFireAtTarget()))
		if kind == "blaze" {
			add(4, behavior.NewMelee(w, m,
				behavior.DefaultMelee()))
		}
	case kind == "evocation_illager" || kind == "illusioner":
		// Spells only (summon_entity / send_event in
		// goals_extra.go); no generic ranged attack.
	case beh == "ranged" || kind == "pillager" ||
		kind == "witch" || kind == "shulker" ||
		kind == "snow_golem" || kind == "llama" ||
		kind == "trader_llama" || kind == "breeze" ||
		kind == "wither":
		if rangedHeld || beh == "ranged" ||
			kind != "pillager" {
			add(3, behavior.NewRangedAttack(w, m, rangedCfg(w, kind)))
		} else {
			add(3, behavior.NewMelee(w, m,
				behavior.DefaultMelee()))
		}
	case kind == "drowned" && rangedHeld:
		add(3, behavior.NewRangedAttack(w, m, rangedCfg(w, kind)))
	case kind == "piglin" && rangedHeld:
		add(3, behavior.NewRangedAttack(w, m, rangedCfg(w, kind)))
	case kind == "hoglin" || kind == "zoglin":
		add(3, behavior.NewChargeAttack(w, m,
			behavior.DefaultChargeAttack()))
		add(4, behavior.NewMelee(w, m, behavior.DefaultMelee()))
	case kind == "iron_golem":
		add(3, behavior.NewDelayedAttack(w, m,
			behavior.DefaultDelayedAttack()))
	case kind == "spider" || kind == "cave_spider" ||
		kind == "wolf" || kind == "fox" || kind == "ocelot" ||
		kind == "cat":
		add(3, behavior.NewMelee(w, m, behavior.DefaultMelee()))
		add(4, behavior.NewLeap(w, m, behavior.DefaultLeap()))
	case cat == "hostile" || cat == "neutral":
		if beh != "villager" && kind != "villager" &&
			kind != "wandering_trader" {
			add(3, behavior.NewMelee(w, m,
				behavior.DefaultMelee()))
		}
	}

	// Passive / neutral life goals.
	if cat == "passive" || kind == "villager" ||
		kind == "wandering_trader" {
		panicCfg := behavior.DefaultPanic()
		panicCfg.SpeedMultiplier = 1.25
		add(1, behavior.NewPanic(w, m, panicCfg))
	}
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
		add(4, behavior.NewTempt(w, m, cfg))
		add(5, behavior.NewBreed(w, m, 1))
	}
	if m.owner != 0 {
		add(5, behavior.NewFollowOwner(w, m,
			behavior.DefaultFollowOwner()))
		add(6, behavior.NewTeleportToOwner(w, m,
			behavior.DefaultTeleportToOwner()))
		add(7, behavior.NewSit(w, m))
	}
	if m.snap.Baby {
		add(6, behavior.NewFollowParent(w, m, 1.1))
	}
	if kind == "ocelot" || kind == "rabbit" || kind == "fox" {
		avoid := behavior.DefaultAvoid()
		avoid.Types = []behavior.AvoidType{
			{Filters: filterPlayer, WalkSpeed: 1,
				SprintSpeed: 1.33}}
		add(4, behavior.NewAvoid(w, m, avoid))
	}
	if kind == "villager" || kind == "wandering_trader" {
		avoid := behavior.DefaultAvoid()
		avoid.Types = []behavior.AvoidType{
			{Filters: func(_ behavior.Mob, o behavior.Actor) bool {
				return o != nil && o.Monster()
			}, WalkSpeed: 0.8, SprintSpeed: 1}}
		add(3, behavior.NewAvoid(w, m, avoid))
	}

	// Wander + look.
	switch {
	case kind == "ender_dragon":
		// Dragon phase goals (goals_extra.go) own flight;
		// generic fly/hover would fight them.
	case kind == "slime" || kind == "magma_cube" ||
		kind == "squid" || kind == "glow_squid":
		// Species goals above own movement.
	case beh == "swim" || kind == "dolphin" ||
		kind == "axolotl" || kind == "turtle" ||
		kind == "guardian" || kind == "elder_guardian" ||
		kind == "tadpole" || kind == "frog":
		add(7, behavior.NewRandomSwim(w, m,
			behavior.DefaultRandomSwim()))
		add(8, behavior.NewSwimIdle(w, m,
			behavior.DefaultSwimIdle()))
	case m.snap.Flies || kind == "bat" || kind == "bee" ||
		kind == "allay" || kind == "parrot" || kind == "vex" ||
		kind == "phantom" || kind == "ghast" ||
		kind == "blaze" || kind == "wither" ||
		kind == "ender_dragon":
		add(7, behavior.NewRandomFly(w, m,
			behavior.DefaultRandomFly()))
		add(8, behavior.NewRandomHover(w, m,
			behavior.DefaultRandomHover()))
	default:
		stroll := behavior.DefaultStroll()
		if cat == "hostile" {
			stroll.Interval = 80
		}
		add(7, behavior.NewStroll(w, m, stroll))
	}
	if kind != "ender_dragon" {
		add(8, behavior.NewLookAtPlayer(w, m, behavior.DefaultLookAt()))
		add(9, behavior.NewRandomLook(w, m,
			behavior.DefaultRandomLook()))
	}
	addExtraGoals(w, m, add)
	return &sel
}

// Goal constructors wired above (hello report; not the 178
// Bedrock ships -- definition-driven assembly is future work).
var wiredGoals = []string{
	// original 40
	"float", "panic", "hurt_by_target", "nearest_attackable_target",
	"owner_hurt_target", "owner_hurt_by_target", "melee_attack",
	"ranged_attack", "fire_at_target", "swell", "avoid_mob_type",
	"leap_at_target", "guardian_attack", "sonic_boom", "swoop_attack",
	"ram_attack", "charge_attack", "delayed_attack",
	"slime_float", "slime_attack", "slime_random_direction",
	"slime_keep_on_jumping", "squid_flee", "squid_dive",
	"squid_move_away_from_ground", "squid_out_of_water",
	"squid_idle", "tempt", "breed", "follow_owner",
	"teleport_to_owner", "stay_while_sitting", "follow_parent",
	"random_stroll", "random_swim", "swim_idle",
	"random_fly", "random_hover", "look_at_player",
	"random_look_around",
	// extended (goals_extra.go)
	"look_at_entity", "look_at_target", "look_at_trading_player",
	"random_look_around_and_sit", "move_towards_target",
	"mount_pathing", "player_ride_tamed", "run_around_like_crazy",
	"controlled_by_player", "move_towards_home_restriction",
	"move_towards_dwelling_restriction", "flee_sun", "restrict_sun",
	"open_door", "break_door", "restrict_open_door",
	"swim_wander", "random_breach", "swim_with_entity", "play",
	"find_underwater_treasure", "swim_up_for_breath",
	"rise_to_liquid_level", "move_to_liquid", "move_to_water",
	"move_to_lava", "move_to_land", "hover", "float_wander",
	"move_around_target", "avoid_block", "move_to_random_block",
	"move_to_block", "go_home", "ocelot_sit_on_block",
	"jump_to_block", "random_search_and_dig", "roll",
	"lay_down", "scared", "sneeze", "croak", "eat_mob",
	"nap", "stalk_and_pounce_on_target", "defend_trusted_target",
	"eat_carried_item", "random_sitting", "beg",
	"pet_sleep_with_owner", "drop_item_for", "play_dead",
	"follow_caravan", "follow_target_captain", "find_mount",
	"follow_mob", "make_love", "receive_love",
	"stomp_turtle_egg", "defend_village_target", "hold_ground",
	"knockback_roar", "melee_box_attack",
	"wither_target_highest_damage", "wither_random_attack_pos_goal",
	"vex_copy_owner_target", "vex_random_move", "stomp_attack",
	"ocelotattack", "jump_around_target", "summon_entity",
	"send_event", "skeleton_horse_trap", "pickup_items",
	"equip_item", "admire_item", "barter", "share_items",
	"charge_held_item", "snacking", "drink_milk", "drink_potion",
	"stay_near_noteblock", "go_and_give_items_to_noteblock",
	"go_and_give_items_to_owner", "eat_block", "lay_egg",
	"take_block", "place_block", "silverfish_merge_with_stone",
	"silverfish_wake_up_friends", "float_tempt",
	"emerge", "roar", "sniff", "investigate_suspicious_location",
	"dig", "move_to_poi", "sleep", "hide", "mingle",
	"move_to_village", "stroll_towards_village",
	"move_through_village", "explore_outskirts", "move_indoors",
	"move_outdoors", "work", "trade_with_player",
	"work_composter", "harvest_farm_block", "fertilize_farm_block",
	"inspect_bookshelf", "offer_flower", "take_flower",
	"raid_garden", "trade_interest",
	"dragondeath", "dragonholdingpattern", "dragonscanning",
	"dragonchargeplayer", "dragonstrafeplayer", "dragonlanding",
	"dragonflaming", "dragontakeoff",
	"nearest_prioritized_attackable_target", "door_interact",
	"target_when_pushed",
}

// ---- tick handling ----

type entry struct {
	kind string
	sel  *goal.Selector
	m    *mob
	// Goal-set identity: a rebuild happens when any of these
	// change. Compared field-wise; the old concatenated key
	// string allocated per mob per tick.
	owned      bool
	baby       bool
	heldKey    string
	profession string
	lastSeen   uint64
}

var entries = map[int64]*entry{}

var theWorld = &world{
	actors: map[int64]*actor{},
	grids:  map[int]*grid{},
}

func handleTick(req Request, buf []Decision) []Decision {
	w := theWorld
	if w.r == nil {
		// One persistent stream: reseeding every tick made
		// every mob draw the same opening random sequence
		// each tick (synchronised stroll/look/repath rolls).
		w.r = &rng{rand.New(rand.NewSource(0x5eed))}
	}
	w.tick, w.day = req.Tick, req.Day
	w.difficulty, w.peaceful = req.Difficulty, req.Peaceful
	w.mobGriefing, w.rain = req.MobGriefing, req.Rain
	if w.raidDims == nil {
		w.raidDims = map[int]bool{}
	} else {
		clear(w.raidDims)
	}
	for _, d := range req.RaidDims {
		w.raidDims[d] = true
	}
	for _, gin := range req.Grids {
		if g, err := w.decodeGridInto(w.grids[gin.Dim], gin); err == nil {
			w.grids[gin.Dim] = g
		} else {
			fmt.Fprintln(os.Stderr, "bad grid:", err)
		}
	}
	clear(w.actors)
	w.players = w.players[:0]
	for _, p := range req.Players {
		held := ""
		if p.Held != nil {
			held = *p.Held
		}
		a := &actor{id: p.ID, kind: "minecraft:player",
			category: "player", player: true, alive: p.Health > 0,
			gamemode: p.GameMode, dim: p.Dim, held: held,
			armour: float32(p.Armour),
			pos:    vec(p.X, p.Y, p.Z),
			vel:    vec(p.VX, p.VY, p.VZ),
			yaw:    float32(p.Yaw), pitch: float32(p.Pitch),
			width: 0.6, height: 1.8}
		for i, piece := range p.Armor {
			if i < 4 && piece != nil {
				a.armor[i] = *piece
			}
		}
		w.actors[p.ID] = a
		w.players = append(w.players, a)
	}
	// Actor views for every snapshot mob first, so goals see
	// each other (nearest/breed/avoid) this tick.
	if w.views == nil {
		w.views = map[int64]*actor{}
	} else {
		clear(w.views)
	}
	views := w.views
	for _, mi := range req.Mobs {
		held := ""
		if mi.Held != nil {
			held = *mi.Held
		}
		a := &actor{id: mi.ID, kind: mi.Kind, category: mi.Category,
			alive: mi.Health > 0, dim: mi.Dim, owner: mi.Owner,
			held: held, baby: mi.Baby, inLove: mi.InLove,
			angry: mi.Angry, sitting: mi.Sitting,
			target: mi.Target,
			pos:    vec(mi.X, mi.Y, mi.Z),
			vel:    vec(mi.VX, mi.VY, mi.VZ),
			yaw:    float32(mi.Yaw), pitch: float32(mi.Pitch),
			width: float32(mi.Width), height: float32(mi.Height)}
		a.setFlag(behavior.FlagBaby, mi.Baby)
		a.setFlag(behavior.FlagInLove, mi.InLove)
		a.setFlag(behavior.FlagAngry, mi.Angry)
		a.setFlag(behavior.FlagSitting, mi.Sitting)
		// FlagIgnited is the swell component's "swelling"
		// state: the swell goal only grows when it is set,
		// and nothing in the snapshot sets it for a normal
		// creeper (only flint ignition travels), so swell
		// never grew. For creepers the goal itself gates
		// growth on distance+line-of-sight.
		a.setFlag(behavior.FlagIgnited, mi.Ignited ||
			shortKind(mi.Kind) == "creeper")
		a.setFlag(behavior.FlagTamed, mi.Owner != 0)
		a.setFlag(behavior.FlagCanFly, mi.Flies)
		a.setFlag(behavior.FlagCanSwim, mi.Behavior == "swim")
		a.setFlag(behavior.FlagSleeping, mi.Sleeping)
		for i, piece := range mi.Armor {
			if i < 4 && piece != nil {
				a.armor[i] = *piece
			}
		}
		a.rider = mi.Rider
		views[mi.ID] = a
		w.actors[mi.ID] = a
	}
	for _, it := range req.Items {
		a := &actor{id: it.ID, kind: "minecraft:item",
			alive: true, dim: it.Dim,
			pos:   vec(it.X, it.Y, it.Z),
			width: 0.25, height: 0.25,
			itemName: it.Name, itemCount: it.Count,
			pickupDelay: it.PickupDelay}
		w.actors[it.ID] = a
	}
	if w.seen == nil {
		w.seen = map[int64]bool{}
	} else {
		clear(w.seen)
	}
	seen := w.seen
	decisions := buf[:0]
	for _, mi := range req.Mobs {
		seen[mi.ID] = true
		if e, ok := entries[mi.ID]; ok {
			e.lastSeen = req.Tick
		}
		e, ok := entries[mi.ID]
		// Only these species swap goal sets by held item
		// (crossbow/trident ranged vs melee). Keying every
		// species on held rebuilt all goals (timers reset)
		// whenever a mob picked up or dropped an item.
		heldKey := ""
		if mi.Held != nil {
			switch shortKind(mi.Kind) {
			case "pillager", "drowned", "piglin":
				heldKey = *mi.Held
			}
		}
		owned := mi.Owner != 0
		if !ok || e.kind != mi.Kind || e.owned != owned ||
			e.baby != mi.Baby || e.heldKey != heldKey ||
			e.profession != mi.Profession {
			m := &mob{world: w}
			m.navigator = &nav{owner: m, finder: path.NewFinder(),
				speed: 1}
			e = &entry{kind: mi.Kind, m: m, owned: owned,
				baby: mi.Baby, heldKey: heldKey,
				profession: mi.Profession, lastSeen: req.Tick}
			entries[mi.ID] = e
			// Goals capture the mob; snapshot fields are
			// refreshed below before the first tick.
			e.m.actor = views[mi.ID]
			e.m.snap = mi
			e.sel = buildGoals(w, e.m)
		}
		m := e.m
		prevTarget := m.target
		m.actor = views[mi.ID]
		m.snap = mi
		m.tick = req.Tick
		if mi.HurtBy != 0 && mi.HurtBy != m.hurtBy {
			m.lastHurtTick = req.Tick
		}
		m.hurtBy = mi.HurtBy
		if ok && prevTarget != 0 {
			// Goal-owned target persists across ticks; the
			// snapshot mirror only seeds a fresh entry.
			m.target = prevTarget
		}
		if mi.Ignited {
			m.swellDir = 1
		}
		if len(mi.Inventory) > 0 || mi.Offhand != nil {
			m.inventory = m.inventory[:0]
			if mi.Offhand != nil {
				m.inventory = append(m.inventory, behavior.Item{
					Name: "offhand:" + *mi.Offhand, Count: 1})
			}
			for _, st := range mi.Inventory {
				m.inventory = append(m.inventory, behavior.Item{
					Name: st.Name, Count: int32(st.Count)})
			}
		}
		if mi.AdmireUntil > req.Tick {
			m.admiring = true
			m.admireEnd = mi.AdmireUntil
			m.barterPending = true
		} else if m.admiring && req.Tick >= m.admireEnd {
			// Sidecar-started admire (velors snapshot lags
			// one tick behind admire_start) ends on its
			// own deadline, not instantly.
			m.admiring = false
		}
		if m.damagers == nil {
			m.damagers = map[int64]float32{}
		}
		if mi.HurtBy != 0 {
			m.damagers[mi.HurtBy]++
		}
		m.resetIntents()
		w.current = m
		e.sel.Tick(false)
		if os.Getenv("MOBAI_DEBUG") != "" && req.Tick%50 == 0 {
			// Debug only: which goals are running for this
			// mob (selector entries are unexported).
			entries := reflect.ValueOf(e.sel).Elem().
				FieldByName("entries")
			var running []string
			for i := 0; i < entries.Len(); i++ {
				en := entries.Index(i)
				if en.FieldByName("running").Bool() {
					gv := reflect.NewAt(
						en.FieldByName("goal").Type(),
						unsafe.Pointer(en.FieldByName(
							"goal").UnsafeAddr())).Elem()
					running = append(running, fmt.Sprintf(
						"%T(p%d)", gv.Interface(),
						en.FieldByName("priority").Int()))
				}
			}
			fmt.Fprintf(os.Stderr, "[mobai-debug] tick %d %s running %v\n",
				req.Tick, mi.Kind, running)
		}
		w.current = nil
		decisions = append(decisions, decisionOf(m))
	}
	for id, e := range entries {
		// Keep goal state through brief absences (decision
		// cap rotation, sim-distance edge): deleting on the
		// first absent tick reset targets/timers and made
		// mobs restart their brains whenever they flickered
		// out of the batch. Prune only long-gone mobs.
		if !seen[id] && req.Tick > e.lastSeen+400 {
			delete(entries, id)
		}
	}
	return decisions
}

func decisionOf(m *mob) Decision {
	d := Decision{ID: m.id, Target: m.target, Swell: m.swellDir,
		Jump: m.jump, Panic: m.panicking, Breed: m.breed,
		Attack: m.attack, Shoot: m.shoot, Sitting: m.sittingSet,
		SetBlocks: m.setBlocks, BreakBlocks: m.breakBlocks,
		Spawns: m.spawns, Drops: m.drops, RemoveSelf: m.removeSelf,
		Doors: m.doors, HeldSet: m.heldSet, Held: m.heldOut,
		ArmorSet: m.armorSet, Effect: m.effectOut, Heal: m.healOut,
		ActorEvents: m.actorEvents, Sleeping: m.sleepingSet,
		PoiClaim: m.poiClaim, AngerDelta: m.angerDelta,
		WorkStamp: m.workStamp, HomeSet: m.homeSet, Ride: m.rideOut,
		TakeItems: m.takeItems, Events: m.eventsOut, InvSet: m.invSet}
	if m.invSet {
		for _, it := range m.inventory {
			if !it.Empty() {
				d.Inventory = append(d.Inventory, StackIn{
					Name: it.Name, Count: int(it.Count)})
			}
		}
	}
	if wp := m.navigator.waypoint(); wp != nil {
		m.moveOut = [3]float64{float64(wp.X), float64(wp.Y),
			float64(wp.Z)}
		d.Move = &m.moveOut
		mult := float64(m.navigator.speed)
		if mult <= 0 {
			mult = 1
		}
		d.Speed = m.snap.Speed * mult
	}
	if m.look != nil {
		m.lookOut = [3]float64{float64(m.look.X), float64(m.look.Y),
			float64(m.look.Z)}
		d.Look = &m.lookOut
	} else if m.yawSet {
		// Goal set body yaw directly (slime/squid): express
		// as a look point ahead of the mob.
		rad := float64(m.yaw) * math.Pi / 180
		m.lookOut = [3]float64{
			float64(m.pos.X) - math.Sin(rad)*4,
			float64(m.pos.Y) + float64(m.height)*0.85,
			float64(m.pos.Z) + math.Cos(rad)*4,
		}
		d.Look = &m.lookOut
	}
	vel := m.velSet
	if vel == nil && (m.swimDir.X != 0 || m.swimDir.Y != 0 ||
		m.swimDir.Z != 0) {
		sd := m.swimDir
		vel = &sd
	}
	if vel != nil {
		m.velOut = [3]float64{float64(vel.X), float64(vel.Y),
			float64(vel.Z)}
		d.Vel = &m.velOut
	}
	if m.teleport != nil {
		m.teleportOut = [3]float64{float64(m.teleport.X),
			float64(m.teleport.Y), float64(m.teleport.Z)}
		d.Teleport = &m.teleportOut
	}
	return d
}

// readRequest reads one request: a v3 frame ("V3" +
// lengths + header + blob) or a legacy JSON line. Grid
// cell slices are attached from the blob in grid order,
// with bounds checked before any allocation sized by
// the frame.
func readRequest(in *bufio.Reader) (Request, error) {
	var req Request
	first, err := in.ReadByte()
	if err != nil {
		return req, err
	}
	if first == '{' {
		line, err := in.ReadBytes('\n')
		if err != nil && len(line) == 0 {
			return req, err
		}
		full := append([]byte{'{'}, line...)
		err = json.Unmarshal(full, &req)
		return req, err
	}
	if first != 'V' {
		return req, fmt.Errorf("bad frame magic %q", first)
	}
	var hdr [9]byte
	if _, err := io.ReadFull(in, hdr[:]); err != nil {
		return req, err
	}
	if hdr[0] != '3' {
		return req, fmt.Errorf("bad frame version %q", hdr[0])
	}
	headerLen := binary.LittleEndian.Uint32(hdr[1:5])
	blobLen := binary.LittleEndian.Uint32(hdr[5:9])
	if headerLen > 16<<20 || blobLen > 8<<20 {
		return req, fmt.Errorf(
			"frame too large: header %d blob %d",
			headerLen, blobLen)
	}
	header := make([]byte, headerLen)
	if _, err := io.ReadFull(in, header); err != nil {
		return req, err
	}
	blob := make([]byte, blobLen)
	if _, err := io.ReadFull(in, blob); err != nil {
		return req, err
	}
	if err := json.Unmarshal(header, &req); err != nil {
		return req, err
	}
	off := 0
	for i := range req.Grids {
		n := req.Grids[i].CellsLen
		if n < 0 || off+n > len(blob) {
			return req, fmt.Errorf(
				"grid cells_len %d overruns blob", n)
		}
		req.Grids[i].raw = blob[off : off+n]
		off += n
	}
	return req, nil
}

// tickReply marshals in the same key order the old
// map[string]any reply did (encoding/json sorts map keys).
type tickReply struct {
	Decisions []Decision `json:"decisions"`
	Type      string     `json:"type"`
	V         int        `json:"v"`
}

func main() {
	in := bufio.NewReaderSize(os.Stdin, 1<<20)
	out := bufio.NewWriter(os.Stdout)
	enc := json.NewEncoder(out)
	var decisionBuf []Decision
	for {
		req, err := readRequest(in)
		if err != nil {
			if err == io.EOF {
				return
			}
			fmt.Fprintln(os.Stderr, "bad request:", err)
			enc.Encode(map[string]any{"type": "error",
				"error": err.Error()})
			out.Flush()
			continue
		}
		switch req.Type {
		case "hello":
			enc.Encode(map[string]any{
				"type": "hello", "engine": "bedrock-entity",
				"protocol": 3, "goals_wired": len(wiredGoals),
				"goals_total": 178})
		case "tick":
			decisionBuf = handleTick(req, decisionBuf)
			enc.Encode(tickReply{Decisions: decisionBuf,
				Type: "decisions", V: 3})
		case "shutdown":
			out.Flush()
			return
		}
		out.Flush()
	}
}
