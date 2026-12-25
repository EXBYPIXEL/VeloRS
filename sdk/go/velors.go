// Package velors is the velors Plugin SDK for Go (subprocess
// JSON-RPC transport). Minimal plugin:
//
//	package main
//
//	import velors "velors/sdk"
//
//	func main() {
//		velors.On("player.chat", func(e *velors.Event) {
//			if e.String("message") == "ping" {
//				e.Player().SendMessage("pong!")
//			}
//		})
//		velors.Command("hello", velors.CommandOpts{Description: "Say hello"},
//			func(sender *velors.Player, args []string) string {
//				return "Hello, " + sender.Name + "!"
//			})
//		velors.Run()
//	}
//
// Build a binary and point velors-plugin.toml runtime.entry at it
// (or entry = "main.go" to run via `go run` on desktop).
// Full API: docs/PLUGINS.md.
package velors

import (
	"bufio"
	"encoding/json"
	"fmt"
	"os"
	"sync"
)

type listener struct {
	event, phase, priority string
	ignoreCancelled        bool
	fn                     func(*Event)
}

type commandDef struct {
	name string
	opts CommandOpts
	fn   func(*Player, []string) string
}

// CommandOpts describes a plugin command for AvailableCommands.
type CommandOpts struct {
	Description string
	Usage       string
	Aliases     []string
	Permission  string
	Params      []string // "name:type" / "name:type:optional"
}

// EventOpts tunes an event handler.
type EventOpts struct {
	Phase           string // "before" (default) | "after"
	Priority        string // lowest|low|normal|high|highest|monitor
	IgnoreCancelled bool
}

var (
	mu        sync.Mutex
	listeners []listener
	commands  []commandDef
	tasks     = map[string]func(){}
	services  = map[string]func(string, any) any{}
	taskSeq   int
	nextID    = 1
	pending   []map[string]any
	in        = bufio.NewReader(os.Stdin)
	onEnable  func()
	onDisable func()
	onLoad    func()
	// Info is the hello payload (plugin id/name/version/config...).
	Info map[string]any
	// Config is the plugin config.toml as a map (refreshed by GetConfig).
	Config map[string]any
)

// On registers a before-event handler.
func On(event string, fn func(*Event)) {
	OnOpts(event, EventOpts{}, fn)
}

// OnAfter registers an after-event (observe-only) handler.
func OnAfter(event string, fn func(*Event)) {
	OnOpts(event, EventOpts{Phase: "after"}, fn)
}

// OnOpts registers an event handler with priority/phase options.
func OnOpts(event string, opts EventOpts, fn func(*Event)) {
	if opts.Phase == "" {
		opts.Phase = "before"
	}
	if opts.Priority == "" {
		opts.Priority = "normal"
	}
	listeners = append(listeners, listener{
		event, opts.Phase, opts.Priority, opts.IgnoreCancelled, fn})
}

// Command registers a plugin command.
func Command(name string, opts CommandOpts,
	fn func(*Player, []string) string) {
	commands = append(commands, commandDef{name, opts, fn})
}

// OnEnable sets the enable hook.
func OnEnable(fn func()) { onEnable = fn }

// OnDisable sets the disable hook.
func OnDisable(fn func()) { onDisable = fn }

// OnLoad sets the load hook.
func OnLoad(fn func()) { onLoad = fn }

// Player is a handle to an online player.
type Player struct {
	ID        int64
	Name      string
	Op        bool
	Gamemode  int
	Dimension int
	Data      map[string]any
}

func playerFrom(data map[string]any) *Player {
	p := &Player{Data: data}
	if data == nil {
		return p
	}
	if v, ok := data["id"].(float64); ok {
		p.ID = int64(v)
	}
	p.Name, _ = data["name"].(string)
	p.Op, _ = data["op"].(bool)
	if v, ok := data["gamemode"].(float64); ok {
		p.Gamemode = int(v)
	}
	if v, ok := data["dimension"].(float64); ok {
		p.Dimension = int(v)
	}
	return p
}

func (p *Player) SendMessage(message string) {
	HostCall("player.send_message",
		map[string]any{"player": p.Name, "message": message})
}

func (p *Player) SendTitle(title, subtitle string) {
	HostCall("player.send_title", map[string]any{
		"player": p.Name, "title": title, "subtitle": subtitle})
}

func (p *Player) Give(item string, count int) {
	HostCall("player.give", map[string]any{
		"player": p.Name, "item": item, "count": count})
}

func (p *Player) Teleport(x, y, z float64) {
	HostCall("player.teleport", map[string]any{
		"player":   p.Name,
		"position": map[string]any{"x": x, "y": y, "z": z}})
}

func (p *Player) Kick(reason string) {
	HostCall("player.kick",
		map[string]any{"player": p.Name, "reason": reason})
}

// World and Inventory are handles over the existing capability-gated host API.
func (p *Player) World() World         { return World{Dimension: p.Dimension} }
func (p *Player) Inventory() Inventory { return Inventory{Player: p.Name} }
func (p *Player) Health() map[string]any {
	return HostCall("player.health", map[string]any{"player": p.Name})
}
func (p *Player) SetHealth(health float64) map[string]any {
	return HostCall("player.set_health", map[string]any{"player": p.Name, "health": health})
}
func (p *Player) SetGamemode(mode int) map[string]any {
	return HostCall("player.set_gamemode", map[string]any{"player": p.Name, "gamemode": mode})
}
func (p *Player) Food() map[string]any {
	return HostCall("player.food", map[string]any{"player": p.Name})
}
func (p *Player) SetFood(food int) map[string]any {
	return HostCall("player.set_food", map[string]any{"player": p.Name, "food": food})
}
func (p *Player) AddXP(amount int) map[string]any {
	return HostCall("player.add_xp", map[string]any{"player": p.Name, "amount": amount})
}
func (p *Player) SendActionBar(message string) {
	HostCall("player.send_actionbar", map[string]any{"player": p.Name, "message": message})
}

// World exposes dimension-aware reads and writes. Spawn calls require dimension 0.
type World struct{ Dimension int }

func GetWorld(dimension int) World { return World{Dimension: dimension} }
func (w World) GetBlock(x, y, z int) map[string]any {
	return HostCall("world.get_block", map[string]any{"x": x, "y": y, "z": z, "dimension": w.Dimension})
}
func (w World) SetBlock(x, y, z int, block string) map[string]any {
	return HostCall("world.set_block", map[string]any{"position": map[string]any{"x": x, "y": y, "z": z}, "block": block, "dimension": w.Dimension})
}
func (w World) GetSpawn() map[string]any {
	return HostCall("world.get_spawn", map[string]any{"dimension": w.Dimension})
}
func (w World) SetSpawn(x, y, z float64) map[string]any {
	return HostCall("world.set_spawn", map[string]any{"position": map[string]any{"x": x, "y": y, "z": z}, "dimension": w.Dimension})
}
func (w World) GetBiome(x, z int) map[string]any {
	return HostCall("world.get_biome", map[string]any{"x": x, "z": z, "dimension": w.Dimension})
}

type Inventory struct{ Player string }

func (i Inventory) Contents() map[string]any {
	return HostCall("player.inventory", map[string]any{"player": i.Player})
}
func (i Inventory) SetItem(slot int, item string, count int) map[string]any {
	return HostCall("inventory.set_item", map[string]any{"player": i.Player, "slot": slot, "item": item, "count": count})
}
func (i Inventory) AddItem(item string, count int) map[string]any {
	return HostCall("player.give", map[string]any{"player": i.Player, "item": item, "count": count})
}
func (i Inventory) RemoveItem(item string, count int) map[string]any {
	return HostCall("inventory.remove_item", map[string]any{"player": i.Player, "item": item, "count": count})
}
func (i Inventory) Clear() map[string]any {
	return HostCall("inventory.clear", map[string]any{"player": i.Player})
}
func GetPlayer(name string) *Player {
	data := HostCall("player.get", map[string]any{"player": name})
	if data == nil {
		return nil
	}
	return playerFrom(data)
}
func EventInfo(event string) map[string]any {
	return HostCall("events.info", map[string]any{"event": event})
}
func EventCounts() map[string]any { return HostCall("events.counts", map[string]any{}) }

func (p *Player) HasPermission(node string) bool {
	r := HostCall("player.has_permission", map[string]any{
		"player": p.Name, "node": node, "op": p.Op})
	if r == nil {
		return false
	}
	ok, _ := r["result"].(bool)
	return ok
}

// Event is a mutable before-event / observe-only after-event.
type Event struct {
	Name string
	Data map[string]any
}

func (e *Event) String(key string) string {
	s, _ := e.Data[key].(string)
	return s
}

func (e *Event) Set(key string, value any) { e.Data[key] = value }

func (e *Event) Cancel() { e.Data["cancelled"] = true }

func (e *Event) Cancelled() bool {
	c, _ := e.Data["cancelled"].(bool)
	return c
}

func (e *Event) Player() *Player {
	if data, ok := e.Data["player"].(map[string]any); ok {
		return playerFrom(data)
	}
	return playerFrom(nil)
}

// Log writes to the server log with the plugin tag.
func Log(level, message string) {
	HostCall("log", map[string]any{"level": level, "message": message})
}

// Broadcast sends a chat message to every player.
func Broadcast(message string) {
	HostCall("broadcast", map[string]any{"message": message})
}

// Players lists online players (snapshot).
func Players() []*Player {
	r := HostCallRaw("players.list", map[string]any{})
	var out []*Player
	if list, ok := r.([]any); ok {
		for _, item := range list {
			if data, ok := item.(map[string]any); ok {
				out = append(out, playerFrom(data))
			}
		}
	}
	return out
}

// GetConfig re-reads config.toml.
func GetConfig() map[string]any {
	Config = HostCall("config.get", map[string]any{})
	return Config
}

// KVGet reads the persisted per-plugin key-value store.
func KVGet(key string) any {
	r := HostCall("kv.get", map[string]any{"key": key})
	if r == nil {
		return nil
	}
	return r["value"]
}

// KVSet writes the persisted per-plugin key-value store.
func KVSet(key string, value any) {
	HostCall("kv.set", map[string]any{"key": key, "value": value})
}

// KVHas reports whether a key exists in the KV store.
func KVHas(key string) bool {
	r := HostCall("kv.has", map[string]any{"key": key})
	return r != nil && r["has"] == true
}

// KVClear empties the KV store.
func KVClear() { HostCall("kv.clear", map[string]any{}) }

// FileRead reads a text file from this plugin's data folder.
func FileRead(path string) string {
	r := HostCall("files.read", map[string]any{"path": path})
	if r == nil {
		return ""
	}
	s, _ := r["content"].(string)
	return s
}

// FileWrite writes a text file in this plugin's data folder.
func FileWrite(path, content string) {
	HostCall("files.write", map[string]any{"path": path, "content": content})
}

// FileList lists entries in this plugin's data folder.
func FileList(path string) []any {
	r := HostCall("files.list", map[string]any{"path": path})
	if r == nil {
		return nil
	}
	entries, _ := r["entries"].([]any)
	return entries
}

// FileExists reports whether a data file exists.
func FileExists(path string) bool {
	r := HostCall("files.exists", map[string]any{"path": path})
	return r != nil && r["exists"] == true
}

// FileDelete deletes a data file.
func FileDelete(path string) {
	HostCall("files.delete", map[string]any{"path": path})
}

// ServiceExists reports whether a service is registered.
func ServiceExists(name string) bool {
	r := HostCall("services.exists", map[string]any{"name": name})
	return r != nil && r["exists"] == true
}

// UnregisterService removes this plugin's service.
func UnregisterService(name string) {
	HostCall("services.unregister", map[string]any{"name": name})
}

// RegisterService exposes a service to other plugins.
func RegisterService(name, version string, priority int,
	fn func(method string, payload any) any) {
	services[name] = fn
	HostCall("services.register", map[string]any{
		"name": name, "version": version, "priority": priority})
}

// CallService calls another plugin's service.
func CallService(name, method string, payload any) any {
	return HostCallRaw("services.call", map[string]any{
		"name": name, "method": method, "payload": payload})
}

func schedule(fn func(), call string, kw map[string]any) int64 {
	taskSeq++
	name := fmt.Sprintf("task-%d", taskSeq)
	tasks[name] = fn
	kw["name"] = name
	r := HostCall(call, kw)
	if r != nil {
		if id, ok := r["task_id"].(float64); ok {
			return int64(id)
		}
	}
	return 0
}

// RunLater schedules fn after delayTicks (20 ticks = 1s).
func RunLater(fn func(), delayTicks int) int64 {
	return schedule(fn, "scheduler.run_later",
		map[string]any{"delay_ticks": delayTicks})
}

// RunTimer schedules fn repeatedly every periodTicks.
func RunTimer(fn func(), delayTicks, periodTicks int) int64 {
	return schedule(fn, "scheduler.run_timer", map[string]any{
		"delay_ticks": delayTicks, "period_ticks": periodTicks})
}

// RunAsyncLater schedules fn after delayMs of real time; the
// callback still runs on the tick thread (safe API access).
func RunAsyncLater(fn func(), delayMs int) int64 {
	return schedule(fn, "scheduler.run_async_later",
		map[string]any{"delay_ms": delayMs})
}

// RunAsyncTimer is RunAsyncLater repeating every periodMs.
func RunAsyncTimer(fn func(), delayMs, periodMs int) int64 {
	return schedule(fn, "scheduler.run_async_timer", map[string]any{
		"delay_ms": delayMs, "period_ms": periodMs})
}

// CancelTask cancels a scheduled task.
func CancelTask(taskID int64) {
	HostCall("scheduler.cancel", map[string]any{"task_id": taskID})
}

// HostCall is the raw host API (see docs/PLUGINS.md).
func HostCall(call string, args map[string]any) map[string]any {
	r := HostCallRaw(call, args)
	if m, ok := r.(map[string]any); ok {
		return m
	}
	return nil
}

// HostCallRaw is HostCall for non-object results.
func HostCallRaw(call string, args map[string]any) any {
	mu.Lock()
	defer mu.Unlock()
	id := nextID
	nextID++
	send(map[string]any{
		"jsonrpc": "2.0", "id": id, "method": "host.call",
		"params": map[string]any{"call": call, "args": args},
	})
	for {
		// A nested inline handler may read our response before its own.
		// Only consume the queued response matching this request ID.
		var msg map[string]any
		for i, queued := range pending {
			if queuedID, ok := queued["id"].(float64); ok && int(queuedID) == id && queued["method"] == nil {
				msg = queued
				pending = append(pending[:i], pending[i+1:]...)
				break
			}
		}
		if msg == nil {
			msg = readMessage()
		}
		if msg == nil {
			return nil
		}
		if msgID, ok := msg["id"].(float64); ok &&
			int(msgID) == id && msg["method"] == nil {
			if errObj, ok := msg["error"].(map[string]any); ok {
				fmt.Fprintf(os.Stderr, "host call %s: %v\n",
					call, errObj["message"])
				return nil
			}
			return msg["result"]
		}
		if method, ok := msg["method"].(string); ok {
			// Interleaved request (e.g. service.call into this
			// same plugin): dispatch inline, no deadlock.
			params, _ := msg["params"].(map[string]any)
			if params == nil {
				params = map[string]any{}
			}
			mu.Unlock()
			result, _ := dispatch(method, params)
			mu.Lock()
			if id, ok := msg["id"]; ok {
				send(map[string]any{
					"jsonrpc": "2.0", "id": id, "result": result})
			}
			continue
		}
		pending = append(pending, msg)
	}
}

func send(msg map[string]any) {
	data, _ := json.Marshal(msg)
	os.Stdout.Write(append(data, '\n'))
}

func readMessage() map[string]any {
	line, err := in.ReadBytes('\n')
	if err != nil && len(line) == 0 {
		return nil
	}
	var msg map[string]any
	if json.Unmarshal(line, &msg) != nil {
		return map[string]any{}
	}
	return msg
}

// Run is the plugin main loop; call it last from main().
func Run() {
	for {
		var msg map[string]any
		if len(pending) > 0 {
			msg, pending = pending[0], pending[1:]
		} else {
			msg = readMessage()
		}
		if msg == nil {
			return
		}
		method, _ := msg["method"].(string)
		params, _ := msg["params"].(map[string]any)
		if params == nil {
			params = map[string]any{}
		}
		result, shutdown := dispatch(method, params)
		if shutdown {
			return
		}
		if id, ok := msg["id"]; ok {
			send(map[string]any{
				"jsonrpc": "2.0", "id": id, "result": result})
		}
	}
}

func dispatch(method string, params map[string]any) (any, bool) {
	switch method {
	case "lifecycle.hello":
		Info, _ = params["plugin"].(map[string]any)
		if Info != nil {
			Config, _ = Info["config"].(map[string]any)
		}
		var ls []map[string]any
		for i, l := range listeners {
			ls = append(ls, map[string]any{
				"event": l.event, "phase": l.phase,
				"priority":         l.priority,
				"ignore_cancelled": l.ignoreCancelled,
				"handler":          fmt.Sprint(i)})
		}
		var cs []map[string]any
		for _, c := range commands {
			cs = append(cs, map[string]any{
				"name": c.name, "description": c.opts.Description,
				"usage": c.opts.Usage, "aliases": c.opts.Aliases,
				"permission": c.opts.Permission, "params": c.opts.Params})
		}
		return map[string]any{"listeners": ls, "commands": cs}, false
	case "lifecycle.load":
		if onLoad != nil {
			onLoad()
		}
	case "lifecycle.enable":
		if onEnable != nil {
			onEnable()
		}
	case "lifecycle.disable":
		if onDisable != nil {
			onDisable()
		}
	case "lifecycle.shutdown":
		return nil, true
	case "event.before", "event.after":
		phase := "before"
		if method == "event.after" {
			phase = "after"
		}
		data, _ := params["data"].(map[string]any)
		if data == nil {
			data = map[string]any{}
		}
		eventName, _ := params["event"].(string)
		if eventName == "form.response" && phase == "after" {
			if fid, ok := data["form_id"].(float64); ok {
				if cb, ok := formCallbacks[int64(fid)]; ok {
					delete(formCallbacks, int64(fid))
					pdata, _ := data["player"].(map[string]any)
					var resp any
					if closed, _ := data["closed"].(bool); !closed {
						resp = data["response"]
					}
					cb(playerFrom(pdata), resp)
				}
			}
		}
		e := &Event{Name: eventName, Data: data}
		handler, _ := params["handler"].(string)
		for i, l := range listeners {
			if l.event == eventName && l.phase == phase &&
				(handler == "" || handler == fmt.Sprint(i)) {
				l.fn(e)
			}
		}
		return e.Data, false
	case "command.execute":
		name, _ := params["command"].(string)
		for _, c := range commands {
			if c.name == name {
				senderData, _ := params["sender"].(map[string]any)
				var args []string
				if raw, ok := params["args"].([]any); ok {
					for _, a := range raw {
						args = append(args, fmt.Sprint(a))
					}
				}
				return map[string]any{
					"message": c.fn(playerFrom(senderData), args)}, false
			}
		}
		return map[string]any{"error": "unknown command"}, false
	case "task.run":
		if fn, ok := tasks[fmt.Sprint(params["name"])]; ok {
			fn()
		}
	case "service.call":
		if fn, ok := services[fmt.Sprint(params["name"])]; ok {
			return fn(fmt.Sprint(params["method"]), params["payload"]), false
		}
		return map[string]any{"error": "no service"}, false
	}
	return map[string]any{}, false
}

// -- UI + plugin AI (forms, sidebar, bossbar, custom UI, mob AI) --

var formCallbacks = map[int64]func(*Player, any){}

func sendForm(playerName string, form map[string]any,
	onResponse func(*Player, any)) int64 {
	form["player"] = playerName
	r := HostCall("player.send_form", form)
	if r == nil {
		return 0
	}
	id, _ := r["form_id"].(float64)
	if onResponse != nil && id != 0 {
		formCallbacks[int64(id)] = onResponse
	}
	return int64(id)
}

// SimpleForm sends a button-list form; onResponse gets the
// button index (float64) or nil when closed.
func SimpleForm(p *Player, title, content string, buttons []string,
	onResponse func(*Player, any)) int64 {
	return sendForm(p.Name, map[string]any{
		"type": "simple", "title": title, "content": content,
		"buttons": buttons}, onResponse)
}

// ModalForm sends a two-button form; onResponse gets bool or nil.
func ModalForm(p *Player, title, content, button1, button2 string,
	onResponse func(*Player, any)) int64 {
	return sendForm(p.Name, map[string]any{
		"type": "modal", "title": title, "content": content,
		"button1": button1, "button2": button2}, onResponse)
}

// CustomForm sends a custom form; elements are maps like
// {"type":"input","text":"Name"} / {"type":"toggle",...} /
// {"type":"slider","min":0,"max":10} / {"type":"dropdown",
// "options":[...]}. onResponse gets []any values or nil.
func CustomForm(p *Player, title string, elements []map[string]any,
	onResponse func(*Player, any)) int64 {
	return sendForm(p.Name, map[string]any{
		"type": "custom", "title": title,
		"elements": elements}, onResponse)
}

// Sidebar sets the player's per-player sidebar in one call
// (diffed server-side, no flicker; max 15 lines).
func Sidebar(p *Player, title string, lines []string) {
	HostCall("ui.sidebar", map[string]any{
		"player": p.Name, "title": title, "lines": lines})
}

// ClearSidebar removes the player's plugin sidebar.
func ClearSidebar(p *Player) {
	HostCall("ui.clear_sidebar", map[string]any{"player": p.Name})
}

// Bossbar shows/updates a boss bar (players nil = everyone).
func Bossbar(id, title string, health float64, color, overlay string,
	players []string) {
	args := map[string]any{"id": id, "title": title,
		"health": health, "color": color, "overlay": overlay}
	if players != nil {
		args["players"] = players
	}
	HostCall("bossbar.show", args)
}

// HideBossbar removes a boss bar.
func HideBossbar(id string) {
	HostCall("bossbar.hide", map[string]any{"id": id})
}

// CustomUI shows a custom JSON UI screen (resource pack defines
// the screen; see docs/PLUGINS.md).
func CustomUI(p *Player, screen string, data map[string]any) {
	HostCall("ui.custom", map[string]any{
		"player": p.Name, "screen": screen, "data": data})
}

// Toast sends a toast notification.
func Toast(p *Player, title, message string) {
	HostCall("player.send_toast", map[string]any{
		"player": p.Name, "title": title, "message": message})
}

// RegisterAI registers a named mob-AI profile: goals is a list
// of goal names or goal maps (see docs/PLUGINS.md). The profile
// is data executed by the server tick loop — no per-tick
// callback — and runs even when vanilla mob AI is off.
func RegisterAI(name string, goals []any) map[string]any {
	return HostCall("ai.register", map[string]any{
		"name": name, "goals": goals})
}

// RegisterAIBase registers a profile composed from a donor mob
// ("zombie") or another profile, adding/removing goals.
func RegisterAIBase(name, base string, add []any,
	remove []string) map[string]any {
	return HostCall("ai.register", map[string]any{
		"name": name, "base": base, "add": add, "remove": remove})
}

// SpawnEntity spawns a mob. ai: "own" | "none" |
// "vanilla:<mob>" | registered profile name | goal list |
// map{"base":..., "add":[...], "remove":[...]} (nil = own).
func SpawnEntity(entityType string, x, y, z float64, ai any) {
	args := map[string]any{"type": entityType,
		"position": map[string]any{"x": x, "y": y, "z": z}}
	if ai != nil {
		args["ai"] = ai
	}
	HostCall("entity.spawn", args)
}

// SetAI changes a live mob's AI (same ai forms as SpawnEntity).
func SetAI(entityID int64, ai any) {
	HostCall("entity.set_ai", map[string]any{
		"id": entityID, "ai": ai})
}
