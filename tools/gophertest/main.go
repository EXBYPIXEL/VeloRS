package main

// GopherTest: joins with gophertunnel (protocol 766) and reports every
// packet decode error (via ErrorLog on stderr: "read packet: ...").
//
// Usage: gophertest [addr] [seconds] [step...]
//   step = "/command ..."  sent as CommandRequest (staggered 0.4s apart)
//        | "sleep:N"       wait N seconds before the next step
//        | "chat:text"     send a chat message
//        | "break:x,y,z"   send a UseItem break-block transaction
// With no steps it sends the original hello + /list probe.
// Interesting packets (AddActor, MoveActorAbsolute, MobEffect,
// ActorEvent, ...) are printed with positions so mob Y (feet) can be
// compared between AddActor and MoveActorAbsolute.

import (
	"fmt"
	"log/slog"
	"net"
	"os"
	"sort"
	"strconv"
	"strings"
	"time"

	"github.com/sandertv/gophertunnel/minecraft"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/login"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

func main() {
	addr := "127.0.0.1:19132"
	seconds := 12.0
	var steps []string
	args := os.Args[1:]
	if len(args) > 0 {
		addr = args[0]
		args = args[1:]
	}
	if len(args) > 0 {
		if s, err := strconv.ParseFloat(args[0], 64); err == nil {
			seconds = s
			args = args[1:]
		}
	}
	steps = args

	counts := map[uint32]int{}
	var order []uint32
	actorType := map[uint64]string{}
	d := minecraft.Dialer{
		ErrorLog:     slog.New(slog.NewTextHandler(os.Stderr, nil)),
		IdentityData: login.IdentityData{DisplayName: "GopherTest", Identity: "11111111-2222-3333-4444-555555555555"},
		PacketFunc: func(header packet.Header, payload []byte, src, dst net.Addr) {
			if src.String() == addr {
				if counts[header.PacketID] == 0 {
					order = append(order, header.PacketID)
				}
				counts[header.PacketID]++
			}
		},
	}
	fmt.Println("dialing", addr)
	conn, err := d.DialTimeout("raknet", addr, 20*time.Second)
	if err != nil {
		fmt.Println("DIAL ERROR:", err)
		os.Exit(2)
	}
	fmt.Println("dial ok, game data:", conn.GameData().WorldName, "spawn", conn.GameData().PlayerPosition)
	if err := conn.DoSpawnTimeout(30 * time.Second); err != nil {
		fmt.Println("DOSPAWN ERROR:", err)
		os.Exit(3)
	}
	fmt.Println("SPAWNED OK")
	if len(steps) == 0 {
		steps = []string{"chat:hello from gophertunnel", "/list"}
	}
	// Send steps from a goroutine so reading (and decode-error
	// reporting) continues while we sleep between commands.
	go func() {
		n := 0
		for _, step := range steps {
			switch {
			case strings.HasPrefix(step, "sleep:"):
				s, _ := strconv.ParseFloat(strings.TrimPrefix(step, "sleep:"), 64)
				fmt.Printf("STEP sleep %.1fs\n", s)
				time.Sleep(time.Duration(s * float64(time.Second)))
			case strings.HasPrefix(step, "break:"):
				parts := strings.Split(strings.TrimPrefix(step, "break:"), ",")
				if len(parts) == 3 {
					var pos [3]int32
					for i, part := range parts {
						v, _ := strconv.ParseInt(strings.TrimSpace(part), 10, 32)
						pos[i] = int32(v)
					}
					fmt.Println("STEP break:", pos)
					_ = conn.WritePacket(&packet.InventoryTransaction{
						TransactionData: &protocol.UseItemTransactionData{
							ActionType:    protocol.UseItemActionBreakBlock,
							BlockPosition: protocol.BlockPos(pos),
							BlockFace:     1,
							HotBarSlot:    0,
						},
					})
				}
				time.Sleep(400 * time.Millisecond)
			case strings.HasPrefix(step, "chat:"):
				msg := strings.TrimPrefix(step, "chat:")
				fmt.Println("STEP chat:", msg)
				_ = conn.WritePacket(&packet.Text{TextType: packet.TextTypeChat, SourceName: "GopherTest", Message: msg})
			default:
				n++
				fmt.Println("STEP cmd:", step)
				_ = conn.WritePacket(&packet.CommandRequest{
					CommandLine:   step,
					CommandOrigin: protocol.CommandOrigin{Origin: protocol.CommandOriginPlayer, UUID: [16]byte{1, 2, 3}, RequestID: fmt.Sprintf("test%d", n)},
				})
				time.Sleep(400 * time.Millisecond)
			}
		}
		fmt.Println("STEPS DONE")
	}()

	deadline := time.Now().Add(time.Duration(seconds * float64(time.Second)))
	chats := 0
	addActors := map[string]int{}
	moveCount := map[uint64]int{}
	for time.Now().Before(deadline) {
		_ = conn.SetReadDeadline(time.Now().Add(2 * time.Second))
		pk, err := conn.ReadPacket()
		if err != nil {
			if strings.Contains(err.Error(), "deadline") {
				continue
			}
			fmt.Println("READ ERROR:", err)
			break
		}
		switch p := pk.(type) {
		case *packet.Text:
			chats++
			fmt.Printf("TEXT type=%d src=%q msg=%q\n", p.TextType, p.SourceName, p.Message)
		case *packet.CommandOutput:
			fmt.Printf("CMDOUT success=%d msgs=%v\n", p.SuccessCount, p.OutputMessages)
		case *packet.AddActor:
			actorType[p.EntityRuntimeID] = p.EntityType
			addActors[p.EntityType]++
			fmt.Printf("ADDACTOR id=%d type=%s pos=(%.2f,%.2f,%.2f) vel=(%.2f,%.2f,%.2f) meta=%v\n",
				p.EntityRuntimeID, p.EntityType, p.Position[0], p.Position[1], p.Position[2],
				p.Velocity[0], p.Velocity[1], p.Velocity[2], p.EntityMetadata)
		case *packet.AddItemActor:
			fmt.Printf("ADDITEM id=%d pos=(%.2f,%.2f,%.2f)\n",
				p.EntityRuntimeID, p.Position[0], p.Position[1], p.Position[2])
		case *packet.MoveActorAbsolute:
			moveCount[p.EntityRuntimeID]++
			// First 3 moves per actor + every 20th, to keep logs sane.
			if moveCount[p.EntityRuntimeID] <= 3 || moveCount[p.EntityRuntimeID]%20 == 0 {
				fmt.Printf("MOVE id=%d type=%s pos=(%.2f,%.2f,%.2f) flags=%d n=%d\n",
					p.EntityRuntimeID, actorType[p.EntityRuntimeID],
					p.Position[0], p.Position[1], p.Position[2], p.Flags, moveCount[p.EntityRuntimeID])
			}
		case *packet.RemoveActor:
			fmt.Printf("REMOVE id=%d type=%s\n", p.EntityUniqueID, actorType[uint64(p.EntityUniqueID)])
		case *packet.MobEffect:
			fmt.Printf("MOBEFFECT id=%d op=%d effect=%d amp=%d particles=%v dur=%d tick=%d\n",
				p.EntityRuntimeID, p.Operation, p.EffectType, p.Amplifier, p.Particles, p.Duration, p.Tick)
		case *packet.ActorEvent:
			fmt.Printf("ACTOREVENT id=%d type=%s event=%d data=%d\n",
				p.EntityRuntimeID, actorType[p.EntityRuntimeID], p.EventType, p.EventData)
		case *packet.Animate:
			fmt.Printf("ANIMATE id=%d action=%d\n", p.EntityRuntimeID, p.ActionType)
		case *packet.SpawnParticleEffect:
			fmt.Printf("PARTICLE name=%s pos=(%.2f,%.2f,%.2f)\n", p.ParticleName, p.Position[0], p.Position[1], p.Position[2])
		case *packet.PlaySound:
			fmt.Printf("SOUND name=%s pos=(%.2f,%.2f,%.2f) vol=%.2f pitch=%.2f\n",
				p.SoundName, p.Position[0], p.Position[1], p.Position[2], p.Volume, p.Pitch)
		case *packet.SetActorData:
			fmt.Printf("SETACTORDATA id=%d type=%s meta=%v\n", p.EntityRuntimeID, actorType[p.EntityRuntimeID], p.EntityMetadata)
		case *packet.SetHealth:
			fmt.Printf("SETHEALTH %d\n", p.Health)
		case *packet.LevelChunk:
			// counted via PacketFunc
		case *packet.Disconnect:
			fmt.Println("DISCONNECT:", p.Message)
		}
	}
	ids := make([]int, 0, len(counts))
	for id := range counts {
		ids = append(ids, int(id))
	}
	sort.Ints(ids)
	fmt.Println("packet counts:")
	for _, id := range ids {
		fmt.Printf("  id=%d count=%d\n", id, counts[uint32(id)])
	}
	fmt.Println("first-seen order:", order)
	fmt.Println("addactor by type:", addActors)
	fmt.Println("chats received:", chats)
	_ = conn.Close()
	fmt.Println("DONE OK")
}
