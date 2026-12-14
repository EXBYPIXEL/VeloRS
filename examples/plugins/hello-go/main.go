// Hello plugin (Go) — copy this folder into plugins/, build the
// binary (go build -o hello-go .) and enable. See docs/PLUGINS.md.
package main

import velors "velors/sdk"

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
		return "salam " + sender.Name + "!"
	})
	velors.Run()
}
