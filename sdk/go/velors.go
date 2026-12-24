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
	// formCallbacks holds one-shot form answer callbacks keyed by form_id.
	formCallbacks = map[uint64]func(*FormResponse){}
	taskSeq       int
	nextID        = 1
	pending       []map[string]any
	in            = bufio.NewReader(os.Stdin)
	onEnable      func()
	onDisable     func()
	onLoad        func()
	// Info is the hello payload (plugin id/name/version/config...).
	Info map[string]any
	// Config is the plugin config.toml as a map (refreshed by GetConfig).
	Config map[string]any
)

// The server only delivers a form answer to plugins that registered a
// form.response listener, so the SDK always subscribes one that routes
// answers to the callbacks registered with the send calls.
func init() {
	listeners = append(listeners, listener{
		event: "form.response", phase: "after", priority: "normal",
		fn: routeFormResponse,
	})
}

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

func (p *Player) HasPermission(node string) bool {
	r := HostCall("player.has_permission", map[string]any{
		"player": p.Name, "node": node, "op": p.Op})
	if r == nil {
		return false
	}
	ok, _ := r["result"].(bool)
	return ok
}

// SendForm sends a raw form (type/title/content/buttons/elements...); the
// answer arrives exactly once on the optional callback as a FormResponse.
// Returns the form_id, or 0 when the host refused the send.
func (p *Player) SendForm(args map[string]any,
	cb func(*FormResponse)) uint64 {
	return SendForm(p, args, cb)
}

func (p *Player) SendSimpleForm(title, content string, buttons []string,
	cb func(*FormResponse)) uint64 {
	return SendSimpleForm(p, title, content, buttons, cb)
}

func (p *Player) SendModalForm(title, content, yesButton,
	noButton string, cb func(*FormResponse)) uint64 {
	return SendModalForm(p, title, content, yesButton, noButton, cb)
}

func (p *Player) SendCustomForm(title string, elements []map[string]any,
	cb func(*FormResponse)) uint64 {
	return SendCustomForm(p, title, elements, cb)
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

// FormResponse is a decoded answer to a plugin form (form.response
// after-event). Button is set for simple/modal answers, Values for
// custom answers, both nil when the player dismissed the form.
type FormResponse struct {
	Player     *Player
	PlayerName string
	FormID     uint64
	Closed     bool
	Button     *int
	Values     []any
	Raw        any
}

// HasAnswer reports whether the player actually answered (not closed).
func (r *FormResponse) HasAnswer() bool { return !r.Closed }

func formPlayerArg(player any) string {
	switch v := player.(type) {
	case *Player:
		return v.Name
	case string:
		return v
	default:
		return ""
	}
}

// SendForm sends a raw form (type/title/content/buttons/elements...).
// The answer arrives exactly once on the optional callback as a
// FormResponse (Closed=true when the player dismissed it). Returns the
// form_id, or 0 when the host refused the send.
func SendForm(player any, args map[string]any,
	cb func(*FormResponse)) uint64 {
	args["player"] = formPlayerArg(player)
	r := HostCall("player.send_form", args)
	if r == nil {
		return 0
	}
	fid, _ := r["form_id"].(float64)
	id := uint64(fid)
	if cb != nil && id != 0 {
		mu.Lock()
		formCallbacks[id] = cb
		mu.Unlock()
	}
	return id
}

// SendSimpleForm sends a simple form with a list of button texts.
func SendSimpleForm(player any, title, content string, buttons []string,
	cb func(*FormResponse)) uint64 {
	list := make([]any, len(buttons))
	for i, b := range buttons {
		list[i] = b
	}
	return SendForm(player, map[string]any{
		"type": "simple", "title": title, "content": content,
		"buttons": list}, cb)
}

// SendModalForm sends a two-button modal form; the callback's button
// index is 0 or 1.
func SendModalForm(player any, title, content, yesButton,
	noButton string, cb func(*FormResponse)) uint64 {
	return SendForm(player, map[string]any{
		"type": "modal", "title": title, "content": content,
		"button1": yesButton, "button2": noButton}, cb)
}

// SendCustomForm sends a custom form (label/input/toggle/slider/dropdown/
// step_slider elements); the callback receives the values array.
func SendCustomForm(player any, title string, elements []map[string]any,
	cb func(*FormResponse)) uint64 {
	list := make([]any, len(elements))
	for i, el := range elements {
		list[i] = el
	}
	return SendForm(player, map[string]any{
		"type": "custom", "title": title, "elements": list}, cb)
}

// CancelFormCallback drops a pending callback (the form answer is then ignored).
func CancelFormCallback(formID uint64) {
	mu.Lock()
	delete(formCallbacks, formID)
	mu.Unlock()
}

func routeFormResponse(e *Event) {
	fid, _ := e.Data["form_id"].(float64)
	id := uint64(fid)
	mu.Lock()
	cb, ok := formCallbacks[id]
	if ok {
		delete(formCallbacks, id)
	}
	mu.Unlock()
	if !ok || cb == nil {
		return
	}
	cb(buildFormResponse(e.Data))
}

func buildFormResponse(data map[string]any) *FormResponse {
	r := &FormResponse{FormID: 0}
	if fid, ok := data["form_id"].(float64); ok {
		r.FormID = uint64(fid)
	}
	r.Closed, _ = data["closed"].(bool)
	switch p := data["player"].(type) {
	case map[string]any:
		r.Player = playerFrom(p)
	case string:
		r.Player = playerFrom(map[string]any{"name": p})
	default:
		r.Player = playerFrom(nil)
	}
	r.PlayerName = r.Player.Name
	r.Raw = data["response"]
	if idx, ok := r.Raw.(float64); ok {
		b := int(idx)
		r.Button = &b
	}
	if vals, ok := r.Raw.([]any); ok {
		r.Values = vals
	}
	return r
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
		msg := readMessage()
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
