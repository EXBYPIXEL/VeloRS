// Hello plugin (Go) — copy this folder into plugins/, build the
// binary (go build -o hello-go .) and enable. See docs/PLUGINS.md.
package main

import (
	"fmt"

	velors "velors/sdk"
)

func main() {
	velors.OnEnable(func() {
		velors.Log("info", "hello-go enabled")
		greeting, _ := velors.Config["greeting"].(string)
		if greeting == "" {
			greeting = "salam"
		}
		velors.RunTimer(func() {
			velors.Broadcast("[hello] " + greeting + " az plugin!")
		}, 20*60, 20*60)
	})
	velors.OnAfter("player.join", func(e *velors.Event) {
		e.Player().SendMessage("khosh umadi! /hello ro emtehan kon")
	})
	velors.On("player.chat", func(e *velors.Event) {
		if e.String("message") == "ping" {
			e.Player().SendMessage("pong! (az hello-go)")
		}
	})
	velors.OnOpts("block.break",
		velors.EventOpts{Priority: "high", IgnoreCancelled: true},
		func(e *velors.Event) {
			if e.String("block") == "minecraft:diamond_ore" {
				e.Cancel()
				e.Player().SendMessage(
					"diamond ore protected-e (hello-go)")
			}
		})
	velors.Command("hello", velors.CommandOpts{
		Description: "Say hello from the plugin",
		Params:      []string{"message:message:optional"},
	}, func(sender *velors.Player, args []string) string {
		count := 0
		if v, ok := velors.KVGet("hellos").(float64); ok {
			count = int(v)
		}
		count++
		velors.KVSet("hellos", count)
		// New read/UI API in a few lines (raw HostCall).
		block := velors.HostCall("world.get_block",
			map[string]any{"x": 0, "y": 64, "z": 0})
		if sender.Name != "CONSOLE" {
			velors.SendSimpleForm(sender, "Hello",
				"salam!", []string{"OK", "Nice"},
				func(r *velors.FormResponse) {
					if r.Closed {
						velors.Log("info",
							r.PlayerName+" closed the hello form")
						return
					}
					velors.Log("info", fmt.Sprintf(
						"%s picked button %d (form %d)",
						r.PlayerName, *r.Button, r.FormID))
				})
		}
		_ = block
		return "salam " + sender.Name + "!"
	})
	velors.Run()
}
