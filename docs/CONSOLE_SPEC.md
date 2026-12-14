# velors Console Specification — Pumpkin replication

Status: **implemented** (2026-12-14, unreleased — ships with the next
phase; no version bump yet). Decisions taken: `$ ` prompt (Pumpkin-exact),
thread/thread-id/target default **off** (opt-in via `log-threads` /
`log-thread-ids` / `log-target`), gold ASCII banner kept above the first
log line with `https://velors.ir`, `HH:MM:SS` timestamp default.
Console code is isolated in `src/main.rs` + the `console` module in
`src/lib.rs`; `src/server.rs` got only a minimal hook (three-way
`log_sink`, `console::configure` at startup/reload, log-file rotation
call) and `src/config.rs` the new `log-*`/`console-*` keys.

Reference: PumpkinMC/Pumpkin, cloned at commit `fa47034`
(`fix(plugin): key permission approvals by plugin file hash (#4950)`) and
**run live** as the official release `0.3.0+26.4-26.70`
(`pumpkin-X64-Linux`) under a 160×50 PTY on 2026-12-14. Typed for real:
`help`, `help 2`, `list`, `version`, Tab-completion on `he`, `stop`.
Raw ANSI captures and the side-by-side terminal image live in
`~/workspace/pumpkin-research/` (`pumpkin-console-raw.bin`,
`velors-console-raw.bin`, `console-compare.png`, `render_compare.py`,
`capture_pty.py`). velors capture is the real `target/release/velors`
(0.5.1) under a PTY: `help`, `version`, `list`, `gamemode`, `stop`.

> Note on the source build: `cargo build --release` first failed with
> `No space left on device` because the clone was in `/tmp` (512 MB tmpfs).
> The clone now lives in `~/workspace/pumpkin-research/Pumpkin`; a debug
> source build there ran 10m22s then was OOM-killed (6 GB cell limit)
> compiling `pumpkin-data`, so the live capture above is the official
> release binary, whose console code matches the cloned source paths
> cited below. Retry with `CARGO_BUILD_JOBS=1` if a source binary is needed.

## 1. What Pumpkin's console actually is (observed live + source)

Pumpkin has **no ASCII banner**. Startup is plain log lines. Everything goes
through `tracing` + `tracing-subscriber`'s `fmt` layer
(`crates/pumpkin-core/src/lib.rs::init_logger`), written through a
`ConsoleWriter` that uses rustyline's `ExternalPrinter`, so log lines print
**above the live prompt** without corrupting the line being typed
(`crates/pumpkin-core/src/logging.rs`). During shutdown you literally see
the `$` prompt redrawn under each log line.

### 1.1 Log line format (defaults)

```
15:40:30  INFO Starting Pumpkin 0.3.0+26.4-26.70 Java Minecraft (Protocol 778) | 1.26.70 Bedrock (Protocol 2259)
15:40:30  WARN Pumpkin is currently under heavy development!
```

Exact ANSI, captured byte-for-byte:

```
\x1b[2m15:40:30\x1b[0m \x1b[32m INFO\x1b[0m Starting \x1b[33mPumpkin\x1b[0m \x1b[92m0.3.0+26.4-26.70\x1b[0m Java Minecraft (Protocol \x1b[34m778\x1b[0m) | \x1b[33m1.26.70\x1b[0m Bedrock (Protocol \x1b[34m2259\x1b[0m)
```

Rules:

- Timestamp: local time, format `[hour]:[minute]:[second]` → `HH:MM:SS`
  only, **dim** (`\x1b[2m…\x1b[0m`). No date.
- Level: right-aligned in width 5 (` INFO`, ` WARN`, `ERROR`, `DEBUG`,
  `TRACE`), coloured, **not bold**: TRACE magenta `35`, DEBUG blue `34`,
  INFO green `32`, WARN yellow `33`, ERROR red `31`
  (tracing-subscriber `FmtLevel`).
- Then one space, then the message. Message-internal colour comes from
  Minecraft `NamedColor` → ANSI via `to_pretty_console()`
  (`crates/pumpkin-util/src/text/color.rs`): Gold→`33`, Green→`92`
  (bright), DarkBlue→`34`, DarkRed→`31`, DarkAqua→`36`, Aqua→`96`,
  Yellow→`93`, Red→`91`, White→`37`, Gray/DarkGray→`90`, DarkPurple→`35`,
  Blue→`94`, LightPurple→`95`, Black→`30`, DarkGreen→`32`.
- **No thread name, no ThreadId, no module/target by default.**
  `pumpkin.toml` `[logging]`: `enabled=true`, `level="info"`,
  `threads=false`, `thread_ids=false`, `target=false`, `color=true`,
  `timestamp=true`, `timestamp_format="[hour]:[minute]:[second]"`,
  `file="latest.log"`. Each can be turned on; `RUST_LOG` env overrides
  `level` (full `EnvFilter` syntax, e.g. `RUST_LOG=debug,pumpkin_core=trace`).
- Level ranking/filtering: `off < error < warn < info < debug < trace`;
  an event prints iff its level ≤ configured level. Same filter for file.
- File log `logs/latest.log`: **no timestamp**, `[LEVEL] message`, ANSI
  stripped and control chars sanitised (a message cannot forge a new log
  record). On startup an existing `latest.log` is gzipped to
  `logs/YYYY-MM-DD-N.log.gz` (yesterday's date, first free N, max 1000);
  rotation also happens at day change. Compression = best.

### 1.2 Startup sequence (exact lines, colours)

1. `Starting {Gold:Pumpkin} {Green:<version>} Java Minecraft (Protocol {DarkBlue:<n>}) | {Gold:<bedrock-version>} Bedrock (Protocol {DarkBlue:<n>})`
2. DEBUG (only at debug level): `Build info: FAMILY: "…", OS: "…", ARCH: "…", BUILD: "Release|Debug"`
3. WARN if debug build: `Pumpkin is running an unoptimized debug build. Do not use this build for performance testing; run \`cargo run --release\` or use a release binary.`
4. WARN `{DarkRed:Pumpkin is currently under heavy development!}`
5. INFO `Report issues on {DarkAqua:https://github.com/Pumpkin-MC/Pumpkin/issues}`
6. INFO `Join our {DarkBlue:Discord} for community support: {Aqua:https://discord.gg/wT8XjrjKkf}`
7. INFO `Consider {DarkPurple:Donating} to {Gold:https://pumpkinmc.org/donate/}`
8. … world/plugin loading lines (dimension names in DarkGreen `32`) …
9. INFO `Started server; took {Gold:97ms}` (measured live: 97 ms)
10. INFO `Server is now running. Connect using port: {Yellow:Java Edition:} {DarkBlue:0.0.0.0:25565} | {Gold:Bedrock Edition:} {DarkBlue:0.0.0.0:19132}`
    — `Server is now running` is the documented readiness string for panels.
11. Prompt appears: `$ `

Shutdown: `stop` prints `{Red:Stopping the server}` (bright red `91`, no
timestamp/level prefix — it is a command reply, not a log event), then INFO
lines `Stopped accepting incoming connections`, `Ending player tasks`,
`All plugins unloaded successfully`, `Starting save.`, … `Completed save!`,
finally INFO `{Red:The server has stopped.}`.

### 1.3 Prompt, editing, completion, hints

- Prompt is exactly **`$ `** (dollar + space), uncoloured.
- rustyline 19, `CompletionType::List`, `EditMode::Emacs`,
  `auto_add_history(true)`. History is in-memory `FileHistory` (not loaded
  from / saved to a file in current code).
- Command word highlighted **bold cyan** `\x1b[1;36m…\x1b[0m` as you type;
  arguments plain. Hint (ghost completion) **bright black** `\x1b[90m…\x1b[0m`.
  Live example: typing `h` shows bold-cyan `h` + grey `elp`.
- Tab completion comes from the real command dispatcher (Brigadier-style):
  completes command names **and arguments** (subcommands, selectors, …),
  with or without a leading `/`; empty line + Tab lists all commands.
  Live: `he<Tab>` → `help`.
- The console thread blocks until the command finishes executing before
  showing the next prompt (reply channel), so output never interleaves
  with the next prompt.
- Empty line: ignored silently (vanilla behaviour), no error.
- Ctrl-C: logs `CTRL-C` at INFO, graceful stop (second Ctrl-C forces exit).
  Ctrl-D: logs `CTRL-D`, graceful stop. SIGTERM/SIGHUP: WARN red
  `Received termination signal; stopping server...`.
- Non-TTY stdin (panel/pipe, or `[commands] use_tty=false`): plain
  `read_line` loop, no prompt/highlight; commands still execute; a line
  without trailing newline logs a WARN. `[commands] use_console=false`
  disables console input entirely. Also `log_console=true` and
  `broadcast_console_to_ops=true` exist in generated `pumpkin.toml`.
- Command replies (`list`, `help`, `version`, `stop`) print **without**
  timestamp/level prefix; only log events have the prefix.

### 1.4 `help` (exact)

Paginated, **7 commands per page**, width-52 rules, Yellow `93`:

```
--------------- <<< Help - Page 1/14 >>> ---------------
/advancement - manage advancement of players
    Usage: /advancement (revoke|grant)
...
--------------- <<< Page 1/14 >>> ---------------
```

- Header/footer dashes + `<<<`/`>>>` in Yellow (`93`); arrows Aqua (`96`)
  when that page exists, Gray (`90`) when not; header text uncoloured.
- Command name Gold (`33`), ` - ` Yellow (`93`), description White (`37`);
  `    Usage: ` Yellow, usage White.
- `help <page>`, `help <command>` (Command/Description/Usage block, labels
  Aqua, command Gold+bold, 52-dash Yellow footer), `help <plugin>`.
- In-game the arrows/commands are clickable (click events); in console the
  same text renders with colours only.

### 1.5 `version` / `list` (exact)

```
Pumpkin 0.3.0+26.4-26.70 (Commit: 6f6321a/release)      <- bright green 92
Empowering everyone to host fast                        <- white 37
and efficient Minecraft servers.
(Minecraft 26.4, Protocol 778)                          <- gold 33
[Github Repository]  [Website]  [Sponsor]  [Contributors]
```

Links are OSC 8 hyperlinks (`\x1b]8;;URL\x1b\\text\x1b]8;;\x1b\\`),
bold+underlined; Github/Website bright blue `94`, Sponsor rainbow
per-letter, Contributors bright yellow `93`.

`list` → `There are 0 of a max of 1000 players online: ` (plain, no prefix).

## 2. velors today (observed live, 0.5.1) — gaps vs Pumpkin

| Aspect | Pumpkin | velors now | Gap |
|---|---|---|---|
| Banner | none, log lines only | ASCII art, bold cyan `1;36` | velors-only; keep or drop (decision §4) |
| Timestamp | `HH:MM:SS` dim | `YYYY-MM-DD HH:MM:SS`, dim only on some lines | date + inconsistent dim |
| Level | width-5, plain colour (`32/33/31/34/35`) | width-5, **bold** (`1;32`…) | bold |
| Thread/module | off by default, opt-in | always `main ThreadId(01) velors::server:` | noisy default (but EXBY asked for thread info — see §4) |
| Colour coverage | every log line coloured | **most lines uncoloured**: `console::log` hard-codes `format_event(..., false)`; only `print_colored` lines in `main.rs` get ANSI | bug |
| Prompt | `$ ` | `velors> ` | branding decision §4 |
| Highlight/hint | bold cyan cmd, grey hint | identical (`1;36` / `90`) | ✅ already matches |
| Completion | dispatcher: names + args, optional `/` | first word only, names+aliases (98), optional `/` | no argument completion |
| History | in-memory only | `.velors_history` file load/save | velors extra, keep |
| Help | paginated 7/page, gold/yellow/white, usage lines | flat list, uncoloured, no usage/paging | restyle |
| Version | coloured block + OSC8 links | one INFO log line | restyle + velors.ir |
| Command replies | no log prefix | mixed: `list`/`stop` prefixed, `help` plain | unify |
| Log file | `logs/latest.log`, `[LEVEL] msg`, gzip rotation | `log-to-file=true` exists; format/rotation to verify | align format |
| Config | `[logging]` 8 keys + `RUST_LOG` | `log-level`, `log-to-file` only | add keys §3.4 |
| Non-TTY | plain stdin, warn if `use_tty` set | plain stdin + WARN line | ✅ close |
| Ctrl-C/D | INFO `CTRL-C`, graceful, 2nd forces | graceful stop, silent | add log line |
| Empty line | ignored | ignored | ✅ |
| Unknown cmd | dispatcher error (red) | WARN + did-you-mean / pass-through note | keep velors text, restyle |

## 3. Replication spec for velors (adapted, Bedrock-only)

### 3.1 Log format

Default line (TTY, colour on):

```
\x1b[2m{HH:MM:SS}\x1b[0m {level-ansi}{LEVEL:>5}\x1b[0m {message}
```

- Level ANSI (non-bold, Pumpkin-exact): TRACE `35`, DEBUG `34`, INFO `32`,
  WARN `33`, ERROR `31`.
- Optional segments, inserted between level and message in this order when
  enabled (verified live with `threads/thread_ids/target=true`,
  `RUST_LOG=debug`): thread name right-aligned to the widest name seen so
  far (plain), `ThreadId(NN)` (plain), then target **dim** with a dim
  colon: `\x1b[2mpumpkin::dedicated_server\x1b[0m\x1b[2m:\x1b[0m`. E.g.
  `15:42:11 DEBUG tokio-rt-worker ThreadId(05) pumpkin_core::server::key_store: Creating encryption keys...`
  and shorter names pad: ` INFO            main ThreadId(01) …`.
  velors today differs: thread+id dim, module cyan `36`, no alignment.
  Defaults per §4 decision.
- Unknown command reply (bright red `91`, underlined + italic pointer):
  ```
  Unknown or incomplete command. See below for error
  nosuchcmd<--[HERE]
  ```
- Colour off / non-TTY / `NO_COLOR`: same text, zero ANSI.
- Message-internal colour helper mirroring NamedColor→ANSI table in §1.1
  (name it e.g. `console::paint(NamedColor::Gold, text)`), no-op when
  colour is off. OSC8 helper for links, emitted only on TTY.
- Every log path must go through the one formatter with the real
  colour flag — fixing the `format_event(..., false)` hard-code is the
  single most visible change. Android drain stays plain text.

### 3.2 Startup / shutdown lines (velors wording, Pumpkin shape)

```
INFO Starting {Gold:velors} {Green:<ver>} Minecraft Bedrock {Gold:1.21.50} (Protocol {DarkBlue:766}, RakNet {DarkBlue:11})
WARN {DarkRed:velors is currently under heavy development!}        (until 1.0)
INFO Report issues on {DarkAqua:https://github.com/EXBYPIXEL/VeloRS/issues}
INFO Website: {Aqua:https://velors.ir}                               (see §5)
INFO … registry/layout/plugin lines …
INFO Started server; took {Gold:<n>ms}
INFO Server is now running. Connect using port: {Gold:Bedrock Edition:} {DarkBlue:0.0.0.0:19132}
$ 
```

Keep the ASCII banner **above** the first log line if retained (§4); it is
velors branding, Pumpkin has none. `stop` reply `{Red:Stopping the server}`
(no prefix), shutdown INFO lines, final INFO `{Red:The server has stopped.}`.
Readiness string for panels: `Server is now running` (document it).

### 3.3 Prompt / editing / completion

- Prompt: `$ ` for exact Pumpkin parity, or keep `velors> ` (§4).
- Keep rustyline `CompletionType::List`; add `EditMode::Emacs` explicitly
  (currently default) and `auto_add_history(true)`; keep `.velors_history`.
- Highlight/hint: already Pumpkin-exact, no change.
- Completion v2: complete arguments for console commands
  (`help <page|command>`, `plugins list|info|enable|disable|reload <id>`,
  `say <…>` none) and, once the console command queue exists, in-game
  command arguments from the command registry. Empty-line Tab lists all.
- External-printer: route log output through rustyline's
  `ExternalPrinter` while the prompt is active so async logs (player join,
  chat) print above the prompt instead of garbling typed input. This needs
  a shared printer handle in `console` (set by `main.rs`, used by
  `console::log`); fall back to `println!` when absent/non-TTY.
- Ctrl-C/Ctrl-D: INFO `CTRL-C` / `CTRL-D`, graceful stop; second Ctrl-C
  forces exit. Empty line ignored (already).

### 3.4 Config (`server.properties`, commented like the rest)

```properties
# Minimum log level: trace|debug|info|warn|error|off. (restart)
log-level=info
# Coloured console output (auto-off when stdout is not a TTY / NO_COLOR set).
log-color=true
# Timestamp in console log lines; format: HH:MM:SS (Pumpkin) or full date.
log-timestamp=true
log-timestamp-format=time        # time|datetime|none
# Show calling thread name / ThreadId / module in log lines.
log-threads=false
log-thread-ids=false
log-target=false
# Also write logs/latest.log ([LEVEL] message, ANSI stripped, daily gzip rotation).
log-to-file=true
# Interactive rustyline console when stdin is a TTY (false = plain stdin, for panels).
console-tty=true
# Accept console commands at all.
console-enabled=true
```

Env override: `VELORS_LOG=debug` (and honour `RUST_LOG` as alias) beats
`log-level`, mirroring Pumpkin.

### 3.5 `help` / `version` / `list`

- `help [page|command]`: Pumpkin layout §1.4 exactly (7/page, 52-wide,
  `93` rules, `33` command, `37` description/usage), over console commands
  first then in-game commands (marked pass-through until queue lands).
  Each console command gains a usage string in `CONSOLE_COMMANDS`.
- `version`: Pumpkin block §1.5 adapted:
  ```
  {92:velors <ver> (Minecraft Bedrock 1.21.50, Protocol 766)}
  {37:Fast multithreaded Minecraft Bedrock server in Rust.}
  {33:(RakNet 11, offline mode)}
  [GitHub Repository]  [Website]  [Contributors]     <- OSC8, bold+underline
  ```
  Website → `https://velors.ir`, GitHub → `https://github.com/EXBYPIXEL/VeloRS`.
- `list`: plain reply, no prefix: `There are N of a max of M players online: <names>`.
- All command replies: no timestamp/level prefix (Pumpkin rule).

## 4. Decisions for EXBY (defaults chosen if no answer)

1. **Thread info**: EXBY originally asked for thread name/number on every
   event; Pumpkin defaults it **off**. Spec default: keep velors behaviour
   available but default `log-threads/thread-ids/target` — proposal:
   desktop default **on** (EXBY's request), Android log unchanged; set the
   three keys to `false` for byte-exact Pumpkin look. *(Needs EXBY pick.)*
2. **Prompt**: `$ ` (Pumpkin-exact) vs `velors> ` (branding). Proposal:
   `velors> ` — it is the one place branding costs nothing.
3. **ASCII banner**: keep (velors identity, already shipped in APK/exe)
   vs drop for Pumpkin purity. Proposal: keep, recoloured Gold `33`
   instead of bold cyan to match the startup palette.
4. **Timestamp**: `HH:MM:SS` (Pumpkin) vs full date. Proposal: `time`
   default, `datetime` available; Android keeps full date.

## 5. velors.ir

`velors.ir` is the future project website; it stays **empty until the
software is complete** — do not publish content, docs, or downloads there
yet, and do not promise features on it. Until then it is referenced only
as a link/placeholder:

- Console: startup line `Website: https://velors.ir`, `version` block
  `[Website]` OSC8 link (§3.2/§3.5).
- `README.md`: one line near the top — `🌐 Website: https://velors.ir
  (coming soon — the site goes live when velors is complete)` — keeping
  the existing logo/photo/GIF sections untouched.
- Docs (`docs/README.md`, this spec): link as the future home of docs/
  downloads, marked "not live yet".
- About/version surfaces (Android app about, `Cargo.toml` `homepage`):
  `homepage = "https://velors.ir"`, repository stays
  `https://github.com/EXBYPIXEL/VeloRS`.
- When the software is complete: site gets landing page, downloads
  (APK/exe/Linux), docs, plugin tutorials — mirroring pumpkinmc.org's role
  for Pumpkin. That launch is a separate, later task.

## 6. Patch plan (apply after Phase D, or in parallel if main.rs/lib.rs free)

All changes isolated to `src/main.rs`, `console` module in `src/lib.rs`,
`src/config.rs` (new keys), `server.properties`, `Cargo.toml` (homepage),
`README.md`/`docs/` (velors.ir line). No `server.rs` change except the
optional one-function routing of its raw `log_line` through `console::log`
for true thread labels (already noted in lib.rs comments).

1. `lib.rs::console`: non-bold level ANSI; `paint()`/NamedColor table;
   OSC8 helper; formatter honours `log-*` config (timestamp mode, threads,
   thread_ids, target); fix colour hard-code; external-printer slot;
   `VELORS_LOG`/`RUST_LOG` override; file logger `[LEVEL] msg` + ANSI
   strip + daily gzip rotation of `logs/latest.log`.
2. `main.rs`: startup/shutdown lines §3.2 (timed `Started server; took
   Xms`, readiness line); prompt/help/version/list §3.3/§3.5;
   argument completion; Ctrl-C/D log lines; register external printer.
3. `config.rs` + `server.properties`: keys §3.4 with comments, `/reload`
   applies log keys live where safe.
4. Tests: formatter golden tests (exact ANSI strings from §1.1), level
   filter ranking, help paging (7/page, arrows grey/aqua), ANSI-strip for
   file log, completion candidates incl. arguments.
5. QA: PTY capture script (`pumpkin-research/capture_pty.py`) re-run on
   velors vs Pumpkin, side-by-side image diff; non-TTY pipe test
   (`printf 'help\nstop\n' | ./velors`); `NO_COLOR=1` test; Android log
   drain unchanged (plain text, full date).
6. Ship per phase rules: APK + exe + Linux via Telegram, GitHub push +
   release, README velors.ir line.

Estimated size: ~600–900 lines changed, no new dependencies (rustyline
already present; gzip via existing `flate2`).
