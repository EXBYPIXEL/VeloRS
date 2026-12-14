# Writing a velors plugin in Go

Go plugins run as a subprocess binary (real Go, modules work) on
desktop builds. Crash-isolated, hot-reloadable. Full reference:
[../PLUGINS.md](../PLUGINS.md). Example: `examples/plugins/hello-go/`.

## 1. Folder + manifest

```
plugins/my-plugin/
  velors-plugin.toml   # runtime.entry = "my-plugin" (the binary)
  main.go, go.mod      # build: go build -o my-plugin .
```

The SDK is `sdk/go` (module `velors/sdk`); use a `replace` directive
while developing inside the repo, as the example does. During
development you can also set `entry = "main.go"` and velors runs
`go run main.go` (desktop, Go toolchain required).

## 2. Code

```go
package main

import velors "velors/sdk"

func main() {
	velors.OnEnable(func() {
		velors.Log("info", "my-plugin enabled")
		velors.RunTimer(func() {
			velors.Broadcast("hello from my-plugin")
		}, 20*60, 20*60)
	})
	velors.OnAfter("player.join", func(e *velors.Event) {
		e.Player().SendMessage("khosh umadi!")
	})
	velors.On("player.chat", func(e *velors.Event) {
		if e.String("message") == "ping" {
			e.Player().SendMessage("pong!")
		}
	})
	velors.OnOpts("block.break",
		velors.EventOpts{Priority: "high", IgnoreCancelled: true},
		func(e *velors.Event) {
			if e.String("block") == "minecraft:diamond_ore" {
				e.Cancel()
				e.Player().SendMessage("protected!")
			}
		})
	velors.Command("kit", velors.CommandOpts{
		Description: "Claim a kit", Permission: "my-plugin.kit",
	}, func(sender *velors.Player, args []string) string {
		sender.Give("minecraft:bread", 4)
		return "kit dadi!"
	})
	velors.Run()
}
```

## 3. Run it

`go build -o my-plugin .`, copy folder into `plugins/`, restart or
`/plugins reload`. Config: `velors.Config` / `velors.GetConfig()`.
State: `velors.KVGet/KVSet`. Log to stderr or `velors.Log`
(stdout is the protocol channel).
