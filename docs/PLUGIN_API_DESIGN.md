# velors Plugin API — Design (Phase B research)

Status: **research + design only. No server code was changed for this document.**
Target: velors 0.3.0, Bedrock 1.21.50 / protocol 766, RakNet 11, Rust,
tokio (network) + dedicated 20 TPS tick thread + rayon pools, desktop
(Linux/Windows) + Android APK. `panic = "abort"`, fat LTO.

Goal languages: **Rust (recommended, full API), Python, Go, PHP.**

---

## 0. Recommendation in one page

Do **not** pick a single runtime. Every mature system converged on either
(a) one VM they own (Bukkit/Paper on JVM, PocketMine on PHP, Endstone on
CPython/C++ over BDS) or (b) a sandbox + a side door (Pumpkin: WASM primary +
native loader; LeviLamina: native C++ + LegacyScriptEngine for JS/Lua/Python).
velors has no VM, ships on Android, and must not let a plugin kill the tick
thread. So:

```
                        ┌─────────────────────────────────────────┐
                        │  velors core (existing server.rs etc.)  │
                        │  hook points fire typed Event records   │
                        └───────────────┬─────────────────────────┘
                                        │
                        ┌───────────────▼─────────────────────────┐
                        │  plugin-core (new, no runtime deps)     │
                        │  EventBus · CommandRegistry · Scheduler │
                        │  PermissionManager · ServiceRegistry    │
                        │  PluginManager (load/enable/disable)    │
                        │  Manifest (velors-plugin.toml)          │
                        └──────┬──────────┬──────────┬────────────┘
                               │          │          │
                    ┌──────────▼───┐ ┌────▼────────┐ ┌▼──────────────────┐
                    │ WASM loader  │ │ subprocess  │ │ native loader     │
                    │ wasmtime +   │ │ JSON-RPC    │ │ cdylib, C ABI     │
                    │ WIT component│ │ over stdio  │ │ TRUSTED ONLY,     │
                    │ PRIMARY      │ │ Python/PHP/ │ │ off by default    │
                    │ Rust full,   │ │ Go (real    │ │ Rust/C, full but  │
                    │ Go (TinyGo), │ │ interpreters│ │ unsafe, no reload │
                    │ Python (big) │ │ desktop)    │ │                   │
                    └──────────────┘ └─────────────┘ └───────────────────┘
```

1. **One typed API, three transports.** Events/commands/host-calls are defined
   once as plain records in a `velors-plugin-api` crate (no tokio, no server
   internals). WIT is generated/hand-mirrored from it, JSON-RPC serialises it,
   the C ABI passes it as versioned structs + JSON for the long tail. A plugin
   author learns one API; the loader is a packaging choice.
2. **WASM (wasmtime Component Model + WIT) is the recommended path** — it is
   what Pumpkin rewrote to after native Rust plugins, for exactly our reasons:
   Rust has no stable ABI, a native crash is a server crash (worse for us:
   `panic=abort`), and one `.wasm` runs on Linux/Windows/Android-arm64.
   Sandboxed, fuel/epoch/memory limits, hot-reloadable.
3. **Subprocess JSON-RPC is the pragmatic path for Python/PHP/Go** with their
   real ecosystems (pip/composer/go modules), crash-isolated by the OS.
   Desktop only — there is no Python/PHP interpreter to spawn inside the
   Android APK, and Android restricts exec. Say so in the docs, don't fake it.
4. **Native dylib is an escape hatch, not the API.** Trusted plugins only,
   explicit config opt-in, versioned C function table (the
   levilamina-rust-loader pattern), no unload/reload guarantee.
5. **Embedded interpreters are rejected**: RustPython is explicitly not
   production-ready (no C extensions — no sqlite/ssl — no `async def`);
   PyO3 needs a matching `libpython` and is painful on Android; embedding PHP
   means shipping `libphp` + a custom SAPI + ZTS builds per platform
   (ext-php-rs's own embed feature says "not intended for production use").
   All three add megabytes and a second runtime to debug, for a worse Python/PHP
   than the subprocess gives for free.
6. **Extism is rejected** in favour of wasmtime directly: Extism's ABI is
   bytes-in/bytes-out and host functions are primitive-typed; we want WIT's
   typed records/resources for events and entities. Extism would be a layer
   we fight, not one that helps.

Honest headline limits (full list in §9): no Bukkit/PocketMine plugin
compatibility (different language + different game), no custom
blocks/items/entities in v1 (Bedrock clients need resource/behaviour packs
for those — a registry API alone does nothing visible), Python-as-WASM
components are 15–35 MB, PHP is desktop-subprocess only, and wasmtime on
Android is lower-tier/untested upstream — **it must be spiked on EXBY's phone
before we commit** (§10, Phase 0.5).

---

## 1. What the existing systems actually do

### 1.1 Bukkit / Spigot (Java) — the reference everyone copies

- **Manifest** `plugin.yml` at jar root. Required: `name`, `version`, `main`
  (FQCN of `JavaPlugin` subclass). Optional: `api-version`, `load`
  (`STARTUP`/`POSTWORLD`), `depend` (hard, load-blocking), `softdepend`,
  `loadbefore`, `provides`, `commands:` (name → description/usage/aliases/
  permission), `permissions:` (node → description/default/children),
  `libraries:` (Maven deps resolved at runtime).
- **Lifecycle**: `onLoad()` → `onEnable()` → `onDisable()`. All `onLoad`s run
  before any `onEnable`. Disabling a plugin unregisters its listeners,
  commands and scheduled tasks.
- **Events**: `Listener` + `@EventHandler(priority, ignoreCancelled)`,
  registered via `PluginManager.registerEvents(listener, plugin)`. Six
  priorities `LOWEST → LOW → NORMAL → HIGH → HIGHEST → MONITOR` (later =
  final say; MONITOR is observe-only by convention). Events implementing
  `Cancellable` can be cancelled *and un-cancelled* by later handlers.
  Event objects are mutable (set join message, set damage, set drops…).
- **Scheduler**: `BukkitScheduler` — `runTask`, `runTaskLater`,
  `runTaskTimer` (ticks, main thread) and `…Asynchronously` variants;
  `BukkitRunnable` for self-cancelling tasks. The async variants are the
  classic footgun: touching the API off the main thread corrupts state.
- **Permissions**: dotted nodes (`myplugin.admin`), defaults
  `true/false/op/not-op`, children (parent node implies children), checked
  with `player.hasPermission(node)`. Permission *plugins* (LuckPerms) attach
  via `PermissionAttachment`; core only defines the node model.
- **Inter-plugin**: `ServicesManager` — register an interface implementation
  with a priority, others look it up (Vault economy/chat/permission is the
  canonical example). Plus custom events fired through the same bus.
- **Classloading**: historically one shared-ish loader space — plugins could
  see each other's classes, causing version conflicts ("jar hell"). This is
  the problem Paper's format exists to fix.
- **Config/data**: `getDataFolder()` (`plugins/<Name>/`), `config.yml`
  copied from jar resources via `saveDefaultConfig()`.

Lesson for velors: the *shape* (manifest + lifecycle + priority/cancellable
events + tick scheduler + permission nodes + services) is proven over 15
years and every Bedrock system below copies it. Copy the shape, not the
single-main-thread assumption.

### 1.2 Paper (Java) — Bukkit, fixed where it hurt

- **`paper-plugin.yml`** (still marked experimental upstream): structured
  dependencies instead of flat lists —
  `dependencies: { server|bootstrap: { Name: { load: BEFORE|AFTER|OMIT,
  required: bool, join-classpath: bool } } }`; `bootstrapper:` and `loader:`
  classes (`PluginBootstrap`/`PluginLoader`) that run before the server
  starts and can build the plugin's classpath (Maven libraries);
  **commands are not declared in YAML** — registered in code via
  `LifecycleEvents.COMMANDS` with the Brigadier command API (typed argument
  trees, suggestions).
- **Classloader isolation**: a paper plugin only sees classes of dependencies
  it declared with `join-classpath: true`. Cycles in load order are detected
  and refuse startup.
- **Lifecycle events** (`LifecycleEvents.*`): registry freeze, command
  registration, etc. — the moments where plugins may add content, separated
  from `onEnable`.
- **Registries**: typed `Registry<T>` access (blocks, items, enchantments…)
  instead of enum lookups; datapack-driven content.
- **Folia schedulers** (also present on Paper): four schedulers —
  `GlobalRegionScheduler` (server-wide), `RegionScheduler` (work owned by a
  location/chunk), `EntityScheduler` (follows an entity), `AsyncScheduler`
  (off-tick I/O). Folia refuses plugins without `folia-supported: true`.
  This is the right model for a multithreaded server, and velors is one
  (tick thread + rayon dimensions/mob AI).

Lesson: structured dependencies, code-registered typed commands, isolation
by default, and scheduler scopes named by *what the task touches*.

### 1.3 PumpkinMC (Rust) — closest relative, read the source

Cloned shallow into `/tmp/research/pumpkin` for this report (read-only;
Pumpkin server is GPL-3.0, its plugin API/WIT is MIT/Apache-2.0 — we take
ideas, copy no code).

- Started with native Rust plugins, **rewrote to WASM + WIT on wasmtime**,
  and published why: Rust ABI instability, native plugins share the host
  address space (crash/security), marketplace distribution needs one
  portable artifact. Now dual: native `.so/.dll/.dylib` loader *and* WASM
  component loader, hot-reload, plugin dependencies, fine-grained plugin
  permission prompts at load, Ed25519/wasmsign2 signing for marketplace.
- The WIT surface is big: `crates/pumpkin-plugin-wit/v0.2/` is ~18.5k lines
  across ~45 interfaces (event, command, scheduler, player, entity, world,
  inventory, forms, boss-bar, scoreboard, ipc, permission, metadata…),
  package-versioned (`pumpkin:plugin@0.2.0`) — the host selects the ABI by
  package version.
- Plugin world exports: `init-plugin`, `on-load(context) -> result`,
  `on-unload`, `metadata` (pure snapshot, must not call host imports),
  `handle-event(event-id, server, borrow<event>)`, `handle-command`,
  `handle-command-suggestion`, `handle-task`, `handle-ipc-message`,
  plus AI-goal and chunk-generation callbacks. Imports are the host API
  interfaces. Events are WIT `record`s with a `cancelled: bool` field;
  blocking handlers get a mutable event (`event.set-*`), non-blocking get
  read-only and `set` returns an error. Five priorities
  (`highest…lowest` — note: inverted naming vs Bukkit, a trap to avoid).
- Metadata (name/version/authors/dependencies/requested permissions) is
  returned by the plugin itself, not a manifest file.
- Languages: Rust (`wasm32-wasip2`), C/C++, Go, Python, C#, Kotlin via WIT
  bindings. Ecosystem is young; no marketplace yet.

Lesson: this is the architecture to mirror at velors scale — but **not** the
size. 18.5k lines of WIT before the API is stable is how you freeze mistakes.
velors v1 WIT should be a few hundred lines (§6) and grow by versioned
addition. Also: metadata-in-code works for WASM but a manifest file is still
better for us because subprocess/native plugins and the server's
enable/disable list need identity *before* running plugin code.

### 1.4 PocketMine-MP (PHP, Bedrock) — the Bedrock incumbent

- **Manifest** `plugin.yml`: required `name`, `version`, `main`, `api`
  (API version list — compatibility is checked, plugin refused if unmatched).
  Optional: `load` (`STARTUP`/`POSTWORLD`), `depend`/`softdepend`,
  `commands:` + `permissions:` (Bukkit-shaped), `extensions:` (required PHP
  extensions with version constraints), `mcpe-protocol`, `os`,
  `src-namespace-prefix` for autoloading. Packaged as `.phar` or folder.
- **Lifecycle/API**: `PluginBase` (`onLoad/onEnable/onDisable`,
  `getServer()`, `getLogger()`, `getDataFolder()`, `getConfig()`,
  `saveDefaultConfig()`, `getScheduler()`), `Listener` classes registered
  with the plugin manager; event handler methods are discovered by
  type-hint, with docblock annotations (`@priority`, `@ignoreCancelled`,
  `@softDepend`, `@notHandler`). Events are cancellable
  (`Cancellable` trait, `cancel()`/`isCancelled()`).
- **Scheduler**: per-plugin scheduler (`scheduleTask`,
  `scheduleDelayedTask`, `scheduleRepeatingTask`, async tasks on a worker
  pool with completion callbacks). Owning the scheduler per plugin means
  disable = cancel everything, cleanly.
- **Data**: `plugin_data/<Name>/` separate from the plugins folder.
- Single-threaded PHP main loop; async is explicit and serialisation-bound.

Lesson: `api:` version gating in the manifest, per-plugin scheduler
ownership, and data-folder separation are all worth copying. PHP authors
coming to velors will expect exactly this shape — our PHP subprocess SDK
should feel like PocketMine (`PluginBase`-like class, listener methods,
`scheduleRepeatingTask`) even though the transport is JSON-RPC.

### 1.5 LeviLamina (C++ over real BDS) + LegacyScriptEngine

- Mod = DLL + `manifest.json` in its own folder under `mods/`; entry class
  registered with `LL_REGISTER_MOD`; `load()` → `enable()` → `disable()`.
  `ll::event::EventBus::emplaceListener<PlayerJoinEvent>(...)`; listeners
  are auto-removed on disable. Commands register in response to
  `ServerCommandRegisterEvent` (timing matters: registering in `enable()`
  is too late on the client). Config via struct-reflection JSON with a
  `version` field + updater. Services, forms, hooks, coroutines.
- **LegacyScriptEngine** is itself a LeviLamina mod providing JS (QuickJS/
  Node), Lua and Python plugins over one API: event callbacks return
  `false` to cancel, `setTimeout`/`setInterval` timers, unified
  Player/Entity/Block/Item classes.
- A community **Rust loader** for LeviLamina shows the sane native pattern:
  a versioned, append-only C ABI header as single source of truth, mirrored
  field-for-field in a `-sys` crate, safe crate on top; host hands the
  plugin a function table (`levi_rs_main(api, handle, out_vtable)`);
  one universal event channel (events serialised, mutate/cancel round-trips)
  instead of per-event bindings; all callbacks on the server thread, with
  `schedule` as the only thread-safe entry point.
- Weakness: native mods are locked to an exact BDS + SDK version and must be
  recompiled per update; a crash is a server crash.

Lesson: manifest-per-folder, auto-cleanup of listeners on disable,
command-registration as an event, and — for our native loader — the
versioned C function table + serialised event channel.

### 1.6 PowerNukkitX / Nukkit (Java, Bedrock)

- Bukkit-shaped: `plugin.yml` (required `name/main/version/api`),
  `PluginBase`, cancellable events, `ServerScheduler`
  (`scheduleTask/Delayed/Repeating`, async pool, `NukkitRunnable`,
  `PluginTask`), registries for blocks/entities, forms/UI APIs.
- PNX adds a compile-time annotation processor: `@PluginMeta` on the main
  class generates `powernukkitx.yml`, `@EventListener` auto-registers
  listeners, `@ScheduleTask(delay, period, async)` auto-schedules. Nice DX,
  but generated-manifest magic is optional for us; a Rust proc-macro
  (`#[velors::plugin]`, `#[event_handler]`) can give the same feel later.

### 1.7 Endstone (Python/C++ over BDS) — "Paper for Bedrock"

Read headers from a shallow clone in `/tmp/research/endstone` (Apache-2.0;
ideas only).

- `Plugin` base: `onLoad/onEnable/onDisable`, `getLogger()`, `getServer()`,
  `getDataFolder()`, `registerEvent<EventType>(fn, priority,
  ignore_cancelled)`. `PluginDescription`: name/version/api-version/load
  order/authors/prefix/provides/depend/soft-depend/load-before/
  default-permission/commands/permissions — i.e. the Bukkit manifest,
  expressed in code (C++ builder macro `ENDSTONE_PLUGIN(...)` exporting
  `init_endstone_plugin()`, or Python class attributes + `pyproject.toml`
  entry point, shipped as a `.whl` into `plugins/`).
- Scheduler: `runTask/runTaskLater/runTaskTimer` + async variants, all
  taking the owning plugin; `cancelTasks(plugin)`.
- `ServiceManager` with priorities, 60+ cancellable events, commands with
  Bedrock-native argument parsing, forms, scoreboards, permissions.
- Python plugins are real CPython in-process (pybind11-style bindings);
  a shared background asyncio loop is provided so plugins don't block the
  server thread. That in-process CPython is exactly what we *can't* copy
  into a Rust+Android binary — hence subprocess.

Lesson: Endstone is the DX target for our Python SDK (decorator event
handlers, `on_enable`, logger, config.toml in `plugins/<name>/`), and proof
that Bedrock plugin authors expect the Bukkit/Paper shape.

### 1.8 BDS Script API (official, `@minecraft/server`)

- Behaviour-pack JavaScript (QuickJS), `manifest.json` declares the script
  module dependency; `config/permissions.json` gates privileged modules
  (`server-net`, `server-admin`).
- **beforeEvents**: fire before the action, cancellable, but *read-only* —
  mutating the world throws; defer with `system.run(...)`.
  **afterEvents**: fire after, not cancellable, free to mutate.
  `system.run/runInterval` timers, watchdog termination event,
  dynamic properties instead of a filesystem (no file access at all),
  custom commands registered in `system.beforeEvents.startup`, callbacks
  run in restricted mode.
- Breaking changes are frequent; API is versioned per module.

Lesson: before/after is a clean mental model and maps onto
cancellable/observe-only. But BDS's read-only-before restriction is a
workaround for re-entrancy in their engine; velors can do better: before
handlers may mutate the *event* and queue *actions*, applied by the core
after dispatch (§5.3). We should still offer `before`/`after` naming in SDKs
as aliases for cancellable/observe, because Bedrock authors know it.

### 1.9 Comparison

| System | Lang | Manifest | Events | Scheduler | Isolation | Reload |
|---|---|---|---|---|---|---|
| Bukkit/Spigot | Java | plugin.yml | priority, cancellable, mutable | main + async | none (shared JVM) | restart-ish |
| Paper | Java | paper-plugin.yml | + lifecycle events | Folia 4 scopes | classloader per plugin | restart |
| Pumpkin | Rust/Go/Py/C#/C | in-code metadata | blocking mutable / non-blocking RO | host scheduler | WASM sandbox (+native) | hot |
| PocketMine | PHP | plugin.yml (+api gate) | priority, cancellable | per-plugin, async pool | none | restart |
| LeviLamina | C++ (+JS/Lua/Py via LSE) | manifest.json | EventBus, auto-unregister | server-thread + executor | none | restart |
| PowerNukkitX | Java | plugin.yml / annotations | cancellable | sync + async pool | classloader | restart |
| Endstone | Python/C++ | code + pyproject/.whl | priority, cancellable | sync + async, per-plugin | none (in-process) | restart |
| BDS Script | JS | manifest.json + permissions.json | before (RO, cancel) / after | system.run timers | script engine per pack | pack reload |


---

## 2. Execution options evaluated

Scored for velors specifically: Rust host, `panic=abort`, tick-thread
latency budget (50 ms/tick total), Android APK, Windows+Linux desktop,
four target languages.

### 2.1 WASM — wasmtime Component Model + WIT ✅ primary

- **How**: plugin = one `.wasm` component; host embeds wasmtime, defines a
  WIT world (`velors:plugin@0.1.0`), `bindgen!` both sides. Rust via
  `wasm32-wasip2` + wit-bindgen (first-class, small components, tens of KB);
  Go via TinyGo + WIT bindings (hundreds of KB, subset of stdlib,
  single-threaded, reflection-heavy packages may break); Python via
  componentize-py (embeds CPython→WASM, **15–35 MB per plugin**, interpreted
  speed, pure-Python deps only unless WASI builds exist); PHP has no clean
  component path today.
- **Safety**: memory-isolated sandbox; trap = plugin error, not server
  crash. Limits are opt-in and must be set: **fuel** (deterministic
  instruction budget per call), **epoch interruption** (wall-clock deadline,
  ~10% overhead, cheaper than fuel), **memory cap** via `ResourceLimiter`.
  No filesystem/network/clock unless host imports grant it (capabilities).
- **Performance**: JIT near-native for Rust/Go; per-event call overhead is
  small vs a 50 ms tick but not free — hot events (move, auth-input) must
  not be dispatched to plugins by default (§5.2).
- **Portability/reload**: same file everywhere; drop-in hot reload;
  versioned WIT package = stable contract across server updates.
- **Costs/risks**: wasmtime+cranelift is a large dependency (binary size,
  compile time); **Android `aarch64-linux-android` is a lower support tier
  upstream (no CI testing/maintainer), Cranelift JIT needs executable-memory
  pages, Pulley interpreter is the fallback and is much slower.** This is
  the single biggest unknown and gets a spike before commitment (§10).
  WIT/tooling still evolves (WASI 0.2 → 0.3 async); pin wasmtime exactly,
  budget for upgrades. Async component model exists but we should start
  synchronous: handlers run on the tick thread with a deadline, like every
  system in §1.

### 2.2 WASM — Extism ❌

Bytes-in/bytes-out ABI, host functions primitive-typed with pointer
marshalling, sync-only, several SDKs dormant. It solves "run untrusted
function" well; we need "typed game API with resources (player/entity
handles)". wasmtime+WIT directly is less code for a better API. (Extism's
manifest-as-policy idea — max memory pages, allowed hosts/paths — is worth
copying into our manifest capabilities.)

### 2.3 Embedded interpreters ❌

| Option | Verdict |
|---|---|
| RustPython | Pure Rust, single binary, but not production-ready, no C extensions (`sqlite3`, `ssl`, numpy…), no `async def`, slower, no stable release to pin. Python authors would hit gaps that look like velors bugs. |
| PyO3 / CPython embed | Real Python, but needs matching `libpython` at runtime or a fragile static-embed story; Android needs CPython cross-compiled; GIL + tick thread = every plugin serialised through one interpreter, crash = server crash. |
| PHP embed (libphp/SAPI, ext-php-rs) | Possible (FrankenPHP/ePHPm prove embedding), but: build PHP with embed SAPI + ZTS per platform incl. Android/Windows cross, implement SAPI callbacks, longjmp bailouts vs Rust unwinding. ext-php-rs embed: "not intended for production use". Huge maintenance for the smallest audience. |
| QuickJS/Lua embed | Technically easy, but not a requested language; BDS authors already have JS there. Revisit only if asked. |

### 2.4 Subprocess + JSON-RPC ✅ secondary (Python/PHP/Go, desktop)

- **How**: server spawns `python3 main.py` / `php main.php` / compiled Go
  binary from the plugin folder; newline-delimited JSON-RPC 2.0 over
  stdin/stdout (stderr = plugin log). Host→plugin: `event.before`,
  `event.after`, `command.execute`, `task.run`, `lifecycle.*`.
  Plugin→host: `host.call` (send message, teleport, set block, scheduler,
  permissions, KV…). SDKs in each language hide the protocol behind a
  PocketMine/Endstone-shaped API.
- **Safety**: best crash isolation there is (OS process); kill/restart with
  backoff; a hung plugin is killed at the before-event deadline and the
  event proceeds uncancelled. But **no sandbox**: a subprocess has the
  server user's full filesystem/network access. Mitigation is honesty +
  manifest capability declaration for *cooperative* SDKs, not enforcement.
  Document: subprocess plugins are trusted code, like Bukkit jars.
- **Performance**: JSON + pipe per event — fine for join/chat/block/command
  (µs–low ms), wrong for per-tick-per-entity. Batch after-events; before
  events are synchronous request/response with a deadline (default 10 ms,
  configurable; strike system disables repeat offenders).
- **Ecosystem**: the real thing — pip, composer, go modules, threads,
  databases, HTTP. This is why Python/PHP authors will actually come.
- **Limits**: desktop only (no interpreter in the APK; Android exec
  restrictions). Process management code (spawn, reap, restart, log
  piping) is real work, and Windows pipe/process semantics differ — test
  there, don't assume.

### 2.5 Native dylib (cdylib, C ABI) ⚠️ trusted escape hatch

- Rust has no stable ABI: exchanging Rust types across separately-built
  libraries is UB unless compiler+flags+deps match exactly. The only sane
  boundary is `extern "C"` + `#[repr(C)]` + a **versioned, append-only
  function table** (host table passed in, plugin vtable returned), with
  opaque handles and JSON for complex payloads — or `abi_stable`/`stabby`
  mirrored types. `libloading` for dlopen/LoadLibrary.
- Zero sandbox, full host privileges, segfault/panic = server death
  (with `panic=abort`, even a *caught* panic story disappears — a panicking
  native plugin aborts velors; plugins must be built `panic=unwind` and
  catch at their boundary, and we still can't survive their segfault).
  Unload is unsafe if any function pointer/vtable/thread/`'static` data
  escapes — so: **no reload, disable = mark inactive, restart to unload.**
  Per-platform/arch/libc builds; Android `.so` loading from app storage has
  its own restrictions.
- Justified only for: first-party/trusted performance plugins (worldgen,
  anti-cheat) where WASM overhead or host access matters. Off by default
  (`plugins.native.enabled = false`), loud warning in log.

### 2.6 Scorecard

| Criterion | WASM/WIT | Subprocess | Native | Embed interp. |
|---|---|---|---|---|
| Rust full API | ✅ | ⚠️ (binary, clunky) | ✅ | — |
| Python | ⚠️ 15–35 MB, slow | ✅ real CPython | — | ❌ gaps |
| Go | ⚠️ TinyGo subset | ✅ real Go | — | — |
| PHP | ❌ | ✅ real PHP | — | ❌ libphp pain |
| Crash isolation | ✅ trap | ✅ process | ❌ | ❌ |
| Sandbox/capabilities | ✅ | ❌ trusted | ❌ trusted | ⚠️ |
| Android APK | ⚠️ spike needed | ❌ | ⚠️ | ❌ |
| Hot reload | ✅ | ✅ restart proc | ❌ | ⚠️ |
| Per-event latency | low | µs–ms (JSON/pipe) | lowest | low |
| Distribution | 1 file, all platforms | folder + runtime present | per-platform builds | in binary |
| Our maintenance | wasmtime pin/upgrade | process mgmt + 3 SDKs | ABI discipline | interpreter per lang |

---

## 3. Architecture

### 3.1 Crates / modules (new code, phased — §10)

```
crates/velors-plugin-api/   # types only: Event records, Action, HostCall,
                            # manifest structs, permission nodes. No deps
                            # beyond serde. This is the contract.
src/plugin/                 # in-server: PluginManager, EventBus,
  mod.rs                    # CommandRegistry, Scheduler, Permissions,
  manifest.rs               # Services, config/data folders, watchdog
  bus.rs  commands.rs
  scheduler.rs  permissions.rs  services.rs
  loader_wasm.rs            # wasmtime host (feature = "wasm-plugins")
  loader_subprocess.rs      # JSON-RPC process host
  loader_native.rs          # libloading C ABI (feature, off by default)
wit/velors-plugin.wit       # WIT world mirroring velors-plugin-api
sdk/rust/  sdk/python/  sdk/php/  sdk/go/   # author-facing SDKs + templates
plugins/                    # runtime folder (next to server / app data)
  <plugin-id>/velors-plugin.toml, plugin.wasm | main.py | main.php | …
  <plugin-id>/config.toml   # user-edited, created from defaults
  <plugin-id>/data/         # plugin-owned files
```

Feature flags keep the base server lean: `wasm-plugins` (default on
desktop, gated on Android spike), `subprocess-plugins` (desktop),
`native-plugins` (off). A build with no plugin features must behave exactly
as today — zero hook overhead beyond an `if bus.has_listeners(event)` check.

### 3.2 Threading rules (non-negotiable, from velors' existing model)

- Player state lives on the **tick thread**; network on tokio; mob AI /
  dimension work on rayon. Plugin **before-events dispatch synchronously on
  the tick thread** at the hook point, with a per-handler deadline
  (WASM epoch / subprocess timeout / native: none — trusted).
- **After-events** are queued and delivered after the tick's simulation
  step (still tick thread for WASM/native; subprocess via its pipe writer).
  Never call plugin code from rayon workers or tokio tasks directly —
  collect, then dispatch. (Pumpkin's `fire_blocking` vs async events, and
  LeviLamina's "callbacks on server thread, `schedule` is the only
  thread-safe entry", are the same rule.)
- **Host calls from async contexts** (scheduler async tasks, subprocess
  background threads) go through a command queue applied on the tick thread
  (`host.queue_action`), returning a future/id where a result is needed.
  Reads that must be current (player position) are only valid synchronously
  inside a handler/task on the tick thread; SDKs document this like
  Folia/Endstone do.
- Total plugin budget per tick: soft cap (default 10 ms of the 50 ms tick)
  with per-plugin timing in `/plugins` output; exceeding handlers get
  strikes, then auto-disable with a clear log line. A plugin must never be
  able to silently eat TPS.

### 3.3 Lifecycle

```
discover → parse manifest → resolve dependencies (topo-sort, cycle = error)
        → load (instantiate wasm / spawn process / dlopen)
        → on_load   (register commands, permissions, services, listeners)
        → enable    (world ready; start tasks)      [load = "startup"|"postworld"]
        → running   (events, commands, tasks)
        → disable   (cancel tasks, unregister listeners/commands/services,
                     on_disable, flush KV; subprocess: graceful shutdown
                     then kill; wasm: drop instance; native: mark inactive)
        → reload    (disable + load fresh; wasm/subprocess only)
```

Dependency semantics copied from Paper, simplified: each dependency has
`required` (default true) and `load = "before"|"after"|"omit"`. Missing
required dep = plugin skipped with reason, server continues. `provides`
lets a plugin satisfy another's dependency (Vault pattern).

### 3.4 Manifest: `velors-plugin.toml`

TOML because velors is Rust (Pumpkin/Endstone configs are TOML; YAML parsers
are a dependency and a footgun). One manifest for all loaders, identity
known before running any plugin code.

```toml
# plugins/welcome/velors-plugin.toml
id = "welcome"                  # unique, [a-z0-9-_], folder name must match
name = "Welcome"
version = "1.0.0"               # semver
api = "0.1"                     # velors plugin API version (PocketMine-style gate)
authors = ["EXBY"]
description = "Greets players, /kit command"
load = "postworld"              # or "startup"

[runtime]
kind = "wasm"                   # wasm | subprocess | native
entry = "welcome.wasm"          # subprocess: "main.py" | "main.php" | binary
# command = ["python3", "main.py"]   # subprocess override, optional

[dependencies]
economy = { required = false, load = "before" }

[capabilities]                  # enforced for WASM; declared+logged for others
filesystem = "data"             # none | data (own folder only) | full (native/subprocess reality)
network = []                    # allowed HTTP hosts, [] = none
# memory_mb = 64                # wasm cap
# event_deadline_ms = 10

[[commands]]                    # declaration for help/AvailableCommands;
name = "kit"                    # handler registered in code (Paper-style)
description = "Claim starter kit"
usage = "/kit"
aliases = ["starter"]
permission = "welcome.kit"

[permissions."welcome.kit"]
description = "Use /kit"
default = "everyone"            # everyone | op | nobody
[permissions."welcome.admin"]
default = "op"
children = ["welcome.kit"]
```

Server-side policy in `velors.toml` / env: enabled loaders, per-plugin
enable/disable list, capability grants (a plugin asking for `network` or
native loading needs an explicit grant; first run logs the request, like
Pumpkin's permission prompt and BDS `permissions.json`).

### 3.5 Config & data

- `plugins/<id>/config.toml`: created on first enable from defaults the
  plugin ships (`config.default.toml` in its folder / SDK `default_config`);
  plugin reads via host call or direct file (subprocess/native) / WASI
  preopen of its own folder (WASM, if capability granted). `/plugins reload
  <id>` re-reads.
- `plugins/<id>/data/`: plugin-owned; plus a host **key-value store**
  (per-plugin, persisted by core, JSON values) so WASM plugins don't need
  filesystem access for simple state — the BDS dynamic-properties lesson.
- Logs: every plugin gets a tagged logger (`[welcome] …`) through the
  existing console formatter with thread/module fields.


---

## 4. API surface v1

### 4.1 Handles, not objects

Plugins never hold pointers/references into server state. They hold
**handles**: `PlayerId` (session-scoped u64 + username + xuid/uuid string),
`EntityId` (runtime id), `DimensionId` (0/1/2), block positions, item
stacks as records (`{ id: "minecraft:diamond", count, damage, name?, lore? }`
— string ids from the existing registry, not numeric runtime ids, so
plugins survive protocol updates). Host calls resolve handles and return
`Err(NotFound)` if the player left / entity died. This is what makes the
same API serialisable to WIT, JSON and C.

### 4.2 Events

Two phases per event where it makes sense (BDS naming, Bukkit semantics):

- **before** — cancellable, event fields mutable, dispatched synchronously
  at the hook point in priority order
  (`lowest → low → normal → high → highest`, Bukkit order; later wins),
  `ignore_cancelled` opt-in per listener, `monitor` priority = observe-only
  (mutations ignored + logged). Handler returns the (possibly mutated)
  event; core applies it.
- **after** — observe-only, queued, cannot cancel; for logging, stats,
  rewards, Discord relays.

v1 event set, mapped to existing velors hook points (line numbers at time
of writing — verify when implementing):

| Event | Phase | Mutable / cancellable | Hook point |
|---|---|---|---|
| `player.pre_login` | before | cancel + kick message | `server.rs handle_login` ~1275 |
| `player.join` | before+after | join message, cancel→kick | `handle_initialized` ~1496 |
| `player.quit` | after | quit message (before-ish, best effort) | `disconnect` ~1077 |
| `player.chat` | before+after | message, recipients, cancel | `handle_chat` ~1585 |
| `player.command` | before | cancel / rewrite line | `handle_command_request` ~5779 |
| `block.break` | before+after | cancel, drops on/off, xp | `break_block` ~2577 |
| `block.place` | before+after | cancel | `handle_use_item_data` ~2834 |
| `player.interact` | before | cancel | `handle_inventory_transaction` ~1971 / block action ~2344 |
| `entity.spawn` | before+after | cancel | `spawn_mob` ~5385, natural spawning in tick |
| `entity.damage` | before+after | amount, cancel | `damage_player` ~3616, `entities::damage_mob` |
| `entity.death` / `player.death` | before(drops/xp)+after | drops, xp, death message | damage paths + `handle_respawn` ~3729 |
| `player.respawn` | after | — | `handle_respawn` |
| `player.move` | after, **opt-in, throttled** | — | auth input ~1702 (never before in v1) |
| `player.gamemode_change`, `player.teleport`, `player.dimension_change` | before+after | cancel | commands/portals |
| `server.tick` | after, opt-in per plugin, period-configurable | — | `tick_world` ~4447 |
| `server.start` / `server.stop`, `plugin.enable/disable` | after | — | lifecycle |
| `custom` | both | payload JSON | fired by plugins via services (§4.6) |

Explicitly **not** v1: packet-level events (Pumpkin exposes them; they pin
plugins to protocol 766 and invite broken-packet bugs of the kind EXBY
already hit — add later behind a capability), inventory click events
(needs the container model to settle), chunk load/generate events
(worldgen hook is a native/WASM phase-4 item), custom block/item/entity
registration (client packs problem, §9).

### 4.3 Handler semantics (re-entrancy)

Inside a before-handler a plugin may: read state via host calls, mutate the
event, send messages, and **queue actions** (teleport, give item, set
block, spawn, kick…) which core applies after dispatch completes, in order.
It may not synchronously mutate the world mid-dispatch — that is BDS's
restricted mode, but expressed as a queue instead of thrown exceptions, so
the same code works in after-handlers and tasks. SDKs expose this as normal
method calls (`player.teleport(...)` queues); the queue is invisible except
for ordering, which is documented.

Errors: a handler that traps/times out/errors is logged with plugin id +
event, treated as "no change, not cancelled", and gets a strike. Three
strikes (configurable) → plugin auto-disabled, server keeps running.
This rule is the whole point of the sandbox/process isolation; native
plugins are exempt because we cannot enforce it — another reason they're
trusted-only.

### 4.4 Commands

- Registered in code during `on_load` (Paper-style) *and* declared in the
  manifest so the server can build the Bedrock `AvailableCommands` packet
  and `/help` before/without running plugin code, and so conflicts are
  detected at load. Manifest/code mismatch = load error with both named.
- Command record: name, aliases, description, usage, permission node,
  argument schema from a **Bedrock-compatible type set** (`string`, `int`,
  `float`, `bool`, `player`, `position`, `block`, `item`, `enum[...]`,
  `message` rest-of-line). Core parses + validates, handler receives typed
  args (Pumpkin `consumed-args` pattern); suggestions callback optional.
- Vanilla name collisions: plugin commands may not shadow vanilla commands
  unless manifest sets `override = true` (Endstone's warning: breaking the
  client command tree breaks every player). Namespaced fallback
  `/welcome:kit` always works (Bukkit pattern).
- Sender = player handle or console; result = success + optional message;
  permission checked by core before dispatch.

### 4.5 Scheduler

Folia scopes mapped onto velors' threads, per-plugin owned (PocketMine/
Endstone: disable cancels everything):

| Scope | Runs on | Use for |
|---|---|---|
| `tick` (global) | tick thread | broadcasts, timers, world time |
| `player(id)` / `entity(id)` | tick thread, dropped if target gone (+ `retired` callback) | delayed welcome, effects |
| `location(dim, pos)` | tick thread (future: dimension rayon pool if simulation splits) | block changes at a place |
| `async` | plugin async pool (bounded) | HTTP, DB, file I/O — **no direct API access**, queue actions back |

Shapes: `run`, `run_later(delay_ticks)`, `run_timer(delay, period)`, each
returning a cancellable `TaskId`. Async uses real time (ms), tick scopes use
ticks. WASM async tasks run on a separate instance/store so a long task
can't block event dispatch; subprocess async is just its own threads.

### 4.6 Permissions (two layers)

1. **Player permission nodes** (Bukkit/PocketMine/Endstone): dotted strings,
   defaults `everyone|op|nobody`, children, `player.has_permission(node)`,
   attachments for permission plugins later. velors today has
   `op_all_players` and command-level checks — v1 adds the node registry +
   per-player grant set persisted with player data; a LuckPerms-style
   plugin can then be built *on* the API instead of into core.
2. **Plugin capabilities** (Pumpkin/BDS): what the plugin itself may do —
   filesystem scope, network hosts, packet access, native loading,
   event deadline/memory. Declared in manifest, granted in server config,
   enforced for WASM, advisory-logged for subprocess/native.

### 4.7 Inter-plugin services

- `services.register(name, version, handler)` / `services.call(name,
  method, payload_json) -> result_json`, priority-ordered providers
  (Bukkit ServicesManager / Endstone). Transport-agnostic JSON payloads so
  a Python economy plugin can serve a Rust shop plugin.
- Custom events: `events.fire("economy.balance_changed", payload)` →
  delivered as `custom` before/after to subscribers (PocketMine/Bukkit
  custom-event pattern, LSE cross-plugin comms).
- Hard dependency via manifest (§3.3) guarantees load order; soft
  dependency + service lookup is the recommended loose coupling.

### 4.8 Host API (v1, grouped)

```
log(level, msg) · server.info() (version, protocol, motd, player count, tps)
players.list() · player.get(id) · player.send_message / send_title / send_popup
player.kick(reason) · player.teleport(dim,pos,yaw,pitch) · player.gamemode get/set
player.health/food/xp get/set · player.has_permission(node) · player.give(item)
player.inventory.get() (read) 
world.get_block(dim,pos) · world.set_block(dim,pos,block) · world.time get/set
world.weather get/set · world.spawn_entity(dim,type,pos) · entity.get(id)
entity.remove(id) · entity.damage(id,amount,cause)
broadcast(msg) · command.dispatch(sender, line)   [capability-gated]
scheduler.* (§4.5) · kv.get/set/delete · config.get() · data_dir()
services.* · events.fire_custom(...)
forms.send(player, form_json) -> response event    [phase 3, Bedrock forms]
```

Everything returns `Result<_, PluginError>` with stable error codes
(`not_found`, `permission_denied`, `invalid_argument`, `capability_denied`,
`timeout`). No host call panics on plugin input — fuzz the JSON/WIT boundary
in tests.

---

## 5. Transports in detail

### 5.1 WASM / WIT (primary)

Sketch of `wit/velors-plugin.wit` (v0.1 — deliberately small):

```wit
package velors:plugin@0.1.0;

interface types {
  record player-ref { id: u64, name: string, xuid: string }
  record block-pos { x: s32, y: s32, z: s32 }
  record item-stack { id: string, count: u8, damage: u16 }
  variant plugin-error { not-found, permission-denied, invalid(string), denied }
}
interface host {            // imports: what the plugin may call
  use types.{player-ref, block-pos, item-stack, plugin-error};
  log: func(level: string, msg: string);
  broadcast: func(msg: string);
  send-message: func(player: u64, msg: string) -> result<_, plugin-error>;
  teleport: func(player: u64, dim: s32, x: f64, y: f64, z: f64)
      -> result<_, plugin-error>;
  get-block: func(dim: s32, pos: block-pos) -> result<string, plugin-error>;
  set-block: func(dim: s32, pos: block-pos, block: string)
      -> result<_, plugin-error>;
  has-permission: func(player: u64, node: string) -> bool;
  kv-get: func(key: string) -> option<string>;
  kv-set: func(key: string, value: string);
  // … scheduler, services, forms added by version, append-only
}
interface events {          // records mirroring velors-plugin-api
  record chat-event { player: u64, message: string, cancelled: bool }
  record block-break-event { player: u64, dim: s32, pos: block-pos,
                             block: string, cancelled: bool, drop-items: bool }
  // …
}
world plugin {
  import host;
  export on-load: func() -> result<_, string>;
  export on-enable: func();
  export on-disable: func();
  export handle-event: func(event-id: u32, payload: string) -> string;
  export handle-command: func(name: string, sender: string, args: string)
      -> result<string, string>;
  export handle-task: func(task-id: u64);
}
```

Design choice inside the choice: **typed records for the hot/common events,
JSON string payload as the escape hatch** (`handle-event` above shows the
pragmatic v1: event-id + JSON in/out, schema from `velors-plugin-api`).
Pumpkin went fully typed (18.5k lines); LeviLamina's Rust loader went fully
serialised (one dynamic channel) and can mutate/cancel *any* event including
other mods'. For velors v1, JSON payloads over WIT keep the WIT tiny, let
the API evolve without breaking compiled plugins (unknown fields ignored),
and reuse the exact same payloads as JSON-RPC and native. Cost: serde in
the guest + no compile-time event typing — mitigated by the Rust SDK
generating typed wrappers from `velors-plugin-api`. Revisit fully-typed WIT
records for the top-5 events in API 0.2 once shapes settle. This is the
single most debatable call in this design; flagging it for EXBY.

Host config: `consume_fuel` **or** epoch interruption (start with epoch,
10 ms deadline per handler + memory cap 64 MB default, both manifest-
tunable within server maxima), no WASI by default; optional WASI preopen
of the plugin's own `data/` when `filesystem = "data"` is granted.
Instance per plugin, store per plugin; async tasks on a second instance.

### 5.2 Subprocess JSON-RPC

Newline-delimited JSON-RPC 2.0, one process per plugin, stderr → tagged
log, stdout is protocol-only (SDKs redirect prints).

```jsonc
// host → plugin (request, before-event: answer before deadline)
{"jsonrpc":"2.0","id":41,"method":"event.before","params":{
  "event":"player.chat","priority":"normal",
  "data":{"player":{"id":7,"name":"EXBY","xuid":"…"},"message":"salam","cancelled":false}}}
// plugin → host (response: mutated event)
{"jsonrpc":"2.0","id":41,"result":{"message":"salam!","cancelled":false}}
// plugin → host (request, any time)
{"jsonrpc":"2.0","id":9,"method":"host.call","params":{
  "call":"player.send_message","args":{"player":7,"message":"khosh umadi"}}}
// host → plugin (notification, after-event / task / lifecycle)
{"jsonrpc":"2.0","method":"event.after","params":{"event":"player.join","data":{…}}}
```

Rules: ids correlate; host calls from inside a before-handler are answered
inline (re-entrancy by design — the pipe is full-duplex and the host
dispatch loop services `host.call` while awaiting the event response);
deadline exceeded → event proceeds unmutated, strike recorded, late
response discarded; process exit → plugin disabled, optional restart with
backoff for after-only plugins; protocol version negotiated in
`lifecycle.hello` (plugin SDK + api version must match manifest).

### 5.3 Native C ABI

```c
// velors_plugin.h — versioned, append-only. Never reorder/remove fields.
typedef struct VelorsHostApi {
  uint32_t abi_version;              // 1
  void (*log)(void* ctx, int level, const char* msg);
  int  (*host_call)(void* ctx, const char* call, const char* args_json,
                    char** out_json);   // same calls/payloads as §4.8
  // new fields appended here in later ABI versions
} VelorsHostApi;
typedef struct VelorsPluginVTable {
  uint32_t abi_version;
  int  (*on_load)(void* self, const VelorsHostApi* host, void* host_ctx);
  void (*on_enable)(void* self);
  void (*on_disable)(void* self);
  int  (*handle_event)(void* self, const char* event, const char* payload_json,
                       char** out_json);  // before-events; return mutated payload
  void (*destroy)(void* self);
} VelorsPluginVTable;
// exported by plugin:
int velors_plugin_init(const VelorsHostApi* host, void* host_ctx,
                       VelorsPluginVTable* out_vtable, void** out_self);
```

Same JSON payloads again — one schema, three transports, as promised.
Rust SDK wraps this in a safe trait; plugin must catch its own panics at
the boundary (host cannot, `panic=abort`).

---

## 6. Example plugins (sketches — API as designed, not yet implemented)

### 6.1 Rust → WASM (recommended, full)

```rust
use velors_plugin::{plugin, event_handler, Plugin, PlayerJoinEvent,
                    BlockBreakEvent, CommandContext};

#[derive(Default)]
struct Welcome;

#[plugin(id = "welcome")]
impl Plugin for Welcome {
    fn on_enable(&mut self, ctx: &mut velors_plugin::Context) {
        ctx.log_info("welcome enabled");
        ctx.register_command("kit", |cmd: &mut CommandContext| {
            let p = cmd.player()?;
            if !p.has_permission("welcome.kit") { return cmd.error("no permission"); }
            p.give("minecraft:bread", 4)?;
            p.send_message("kit dadi, noshe jan!");
            Ok(())
        });
        ctx.scheduler().tick().run_timer(0, 20 * 60, |ctx| {
            ctx.broadcast("server velors — /kit baraye shoru");
        });
    }
}

#[event_handler(priority = "normal")]
fn on_join(e: &mut PlayerJoinEvent) {
    e.join_message = format!("§a{} umad!", e.player.name);
    e.player.send_title("khosh umadi", "velors");
}

#[event_handler(priority = "high", ignore_cancelled = true)]
fn protect_spawn(e: &mut BlockBreakEvent) {
    if e.pos.within_radius(0, 64, 0, 16) && !e.player.has_permission("welcome.admin") {
        e.cancelled = true;
        e.player.send_message("spawn protected-e");
    }
}
```
Build: `cargo build --target wasm32-wasip2 --release` → drop
`welcome.wasm` + `velors-plugin.toml` into `plugins/welcome/`. Hot reload
with `/plugins reload welcome`.

### 6.2 Python → subprocess (real CPython, desktop)

```python
# plugins/welcome/main.py   (manifest runtime.kind = "subprocess")
from velors import Plugin, event_handler, command

class Welcome(Plugin):
    def on_enable(self):
        self.logger.info("welcome enabled")
        self.scheduler.run_timer(self.announce, delay=0, period=20 * 60)

    def announce(self):
        self.server.broadcast("server velors — /kit baraye shoru")

    @event_handler("player.join")
    def on_join(self, e):
        e.join_message = f"§a{e.player.name} umad!"
        e.player.send_title("khosh umadi", "velors")

    @event_handler("block.break", priority="high", ignore_cancelled=True)
    def protect_spawn(self, e):
        if e.pos.within_radius(0, 64, 0, 16) and not e.player.has_permission("welcome.admin"):
            e.cancelled = True
            e.player.send_message("spawn protected-e")

    @command("kit", permission="welcome.kit")
    def kit(self, sender, args):
        sender.give("minecraft:bread", 4)
        sender.send_message("kit dadi, noshe jan!")

if __name__ == "__main__":
    Welcome().run()
```
Endstone/PocketMine-shaped on purpose. `pip` packages available; runs on
desktop builds only.

### 6.3 PHP → subprocess (PocketMine-shaped, desktop)

```php
<?php
// plugins/welcome/main.php
use Velors\PluginBase;
use Velors\event\PlayerJoinEvent;
use Velors\event\BlockBreakEvent;

final class Welcome extends PluginBase {
    public function onEnable(): void {
        $this->getLogger()->info("welcome enabled");
        $this->getScheduler()->scheduleRepeatingTask(
            fn() => $this->getServer()->broadcastMessage("server velors — /kit"),
            20 * 60);
    }
    public function onJoin(PlayerJoinEvent $e): void {          // listener method
        $e->setJoinMessage("§a" . $e->getPlayer()->getName() . " umad!");
    }
    public function onBreak(BlockBreakEvent $e): void {
        if ($e->getBlockPos()->withinRadius(0, 64, 0, 16)
            && !$e->getPlayer()->hasPermission("welcome.admin")) {
            $e->cancel();
        }
    }
    public function onCommand($sender, string $name, array $args): bool {
        if ($name === "kit") { $sender->give("minecraft:bread", 4); return true; }
        return false;
    }
}
```
A PocketMine author should feel at home; it is not PocketMine-compatible
code (different classes), and we must not claim otherwise.

### 6.4 Go → WASM (TinyGo) or subprocess (full Go)

```go
package main

import velors "github.com/EXBYPIXEL/velors/sdk/go"

func init() {
	velors.OnEnable(func(ctx *velors.Context) {
		ctx.LogInfo("welcome enabled")
		ctx.RegisterCommand("kit", func(cmd *velors.CommandContext) error {
			p := cmd.Player()
			if err := p.Give("minecraft:bread", 4); err != nil { return err }
			return p.SendMessage("kit dadi, noshe jan!")
		})
	})
	velors.OnPlayerJoin(func(e *velors.PlayerJoinEvent) {
		e.JoinMessage = "§a" + e.Player.Name + " umad!"
	})
	velors.OnBlockBreak(func(e *velors.BlockBreakEvent) {
		if e.Pos.WithinRadius(0, 64, 0, 16) && !e.Player.HasPermission("welcome.admin") {
			e.Cancelled = true
		}
	})
}
func main() {} // wasm: tinygo build -target=wasip2 · subprocess: go build
```
Same SDK surface; manifest `runtime.kind` picks the transport. TinyGo
subset limits apply to the WASM build only.


---

## 7. What we deliberately take from each system

| Idea | From |
|---|---|
| Manifest + lifecycle + priority/cancellable/mutable events + permission nodes + services | Bukkit |
| Structured dependencies, code-registered typed commands, isolation by default, lifecycle moments | Paper |
| Folia scheduler scopes (global/entity/location/async) | Paper/Folia |
| WASM+WIT primary, native side door, capability prompts, hot reload, signing later | Pumpkin |
| `api:` version gate, per-plugin scheduler ownership, data folder separation, PHP DX shape | PocketMine |
| Folder-per-plugin + manifest, listeners auto-removed on disable, versioned C table for native, serialised event channel | LeviLamina (+ Rust loader) |
| Annotation/macro DX (`#[event_handler]`), registries later | PowerNukkitX |
| Python DX (decorators, config.toml, `.whl`-like drop-in folder), service priorities | Endstone |
| before/after naming, capability permissions file, KV instead of raw FS | BDS Script API |
| Manifest-as-policy (memory/hosts/paths caps) | Extism |

## 8. Security model

- WASM plugins: untrusted by default. Sandbox + fuel/epoch + memory cap +
  capability grants. Signing (Ed25519, Pumpkin/wasmsign2 pattern) only if a
  marketplace ever exists — not v1.
- Subprocess/native plugins: **trusted code with the server user's
  privileges**, exactly like Bukkit jars and PocketMine phars. The docs and
  the load-time log line must say this plainly. Capability declarations are
  documentation, not enforcement, for these loaders.
- All plugin input (manifest, JSON, WIT payloads, command args) is
  untrusted input to core: validate, bound sizes, no panics, fuzz targets
  for the payload parsers.
- Secrets: plugins never receive server config secrets; KV/config are
  per-plugin; a plugin cannot read another plugin's folder (WASM enforced,
  others by convention + docs).

## 9. Honest limits

1. **No compatibility** with Bukkit/Paper (Java), PocketMine (PHP classes),
   Nukkit, Endstone or LeviLamina plugins. Similar shape, different API.
   Porting a simple plugin = an afternoon; running one unchanged = never.
2. **Android**: subprocess Python/PHP/Go does not work in the APK (no
   interpreter, exec restrictions). WASM on Android is the plan but is
   lower-tier upstream and unproven on EXBY's phone until spiked; if
   Cranelift JIT fails there, Pulley interpreter = noticeably slower
   plugins, or plugins become desktop-only for v1. Native `.so` on Android
   is possible in principle, restricted in practice.
3. **Python**: WASM build = 15–35 MB/plugin, interpreted, pure-Python deps;
   subprocess = real Python but desktop-only. There is no option that is
   small + fast + Android + full-ecosystem. Pick per plugin.
4. **PHP**: subprocess desktop only. No WASM path, no embed. PocketMine
   authors get a familiar shape, not their plugins.
5. **Go**: WASM = TinyGo subset (stdlib gaps, single thread); full Go =
   subprocess desktop.
6. **Native**: crash = server crash, no sandbox, no reload, per-platform
   builds, ABI discipline forever. Trusted only.
7. **Custom content**: no custom blocks/items/entities/biomes in v1.
   Bedrock clients need resource/behaviour packs sent by the server for
   custom content to render/behave; a registry API without pack generation
   + client negotiation is a lie. Phase 4 at earliest, scoped separately.
8. **Hot events**: no cancellable move/auth-input/packet events in v1;
   per-tick entity events would blow the tick budget through any transport.
9. **Tick budget is shared**: plugins run on the tick thread for
   before-events. Deadlines + strikes contain abuse, but 20 heavy plugins
   will still cost TPS. `/plugins` timing output is a v1 requirement, not
   a nicety.
10. **API stability**: API 0.x will break. Manifest `api = "0.1"` gate +
    append-only WIT/C ABI + unknown-JSON-field tolerance minimise breakage,
    but early plugin authors must expect changes until 1.0.
11. **Binary size / build time**: wasmtime+cranelift will grow the binary
    and CI time materially; measure in the spike, consider feature-gating
    WASM out of the APK if size hurts.
12. **Forms/UI, scoreboards, bossbars, inventory manipulation**: designed
    for (host-call groups reserved) but phased after core events/commands;
    Bedrock forms need response-event plumbing.

## 10. Implementation plan (phased, each phase shippable)

**Phase 0 — core, no loader (validates the API shape)**
`velors-plugin-api` types; manifest parser; PluginManager/EventBus/
CommandRegistry/Scheduler/Permissions/Services in `src/plugin/`; hook
points for join/quit/chat/block break/place/command/damage/death/spawn
with `has_listeners` fast path; one in-tree test plugin (compiled in,
feature-gated) proving cancel/mutate/command/scheduler; `/plugins` console
+ in-game command with per-plugin timing. *Exit test: EXBY joins with the
real client, chat/block/command events fire, cancelling block-break in
spawn works, TPS unchanged with no plugins.*

**Phase 0.5 — wasmtime Android spike (go/no-go, before committing)**
Throwaway branch: embed wasmtime, load a hello component, call it from the
tick thread, measure binary size + call latency on desktop and in the APK
on EXBY's phone (Cranelift vs Pulley). *Exit: written go/no-go; if no-go,
WASM becomes desktop-only and Android gets native-trusted or nothing in v1.*

**Phase 1 — subprocess loader + Python & PHP SDKs (fastest real plugins)**
Process host (spawn/pipe/deadline/strikes/restart), JSON-RPC protocol,
Python SDK (Endstone-shaped) + template, PHP SDK (PocketMine-shaped) +
template, example welcome/kit/protect plugins, docs page. *Exit: Python
and PHP welcome plugins run on desktop, kill -9 the plugin process and the
server survives, hung before-handler times out and chat still works.*

**Phase 2 — WASM loader + Rust SDK (the recommended path)**
WIT world v0.1, wasmtime host with epoch+memory limits and capability
grants, Rust SDK crate + proc-macros + template, hot reload, Go/TinyGo
template. *Exit: Rust welcome plugin as `.wasm` on desktop + (per spike)
Android, infinite-loop plugin traps at deadline and gets disabled after
strikes, reload without restart.*

**Phase 3 — depth**
Forms + response events, inventory read/give/take, scoreboard/bossbar
host calls, player permission persistence + attachments, services/custom
events polish, command suggestions, config reload, KV persistence,
plugin timings UI. *Exit: an economy + shop pair of plugins (different
languages) talking via services.*

**Phase 4 — native loader + content (only if demanded)**
C ABI header + Rust native SDK, trusted-only gating; custom
items/blocks via generated resource/behaviour packs (separate design);
packet events behind capability; signing/marketplace only if distribution
becomes real.

Order rationale: core first because every loader needs it; subprocess
before WASM because it proves the API with real Python/PHP in days, while
WASM is the bigger dependency bet that the spike de-risks; Rust/WASM is
still the recommended long-term path and gets the best SDK.

## 11. Open questions for EXBY

1. JSON-payload-over-WIT for v1 (§5.1) vs fully-typed WIT records from day
   one (Pumpkin-style, much more upfront work, better compile-time safety)?
2. Android: if the wasmtime spike fails on your phone, is desktop-only
   plugins for v1 acceptable, or do we spend time on Pulley/native?
3. Manifest format TOML (recommended) vs YAML (Bukkit/PocketMine familiarity)?
4. Before-event deadline default 10 ms and 3-strikes auto-disable — sane?
5. Which example plugin should be the real first one: welcome/kit,
   spawn-protect, economy, or something you actually want on your server?

## 12. Sources

Research done 2026-12-14: web search + shallow read-only clones of
Pumpkin (`crates/pumpkin-plugin-wit/v0.2`, plugin-api) and Endstone
(`include/endstone/plugin/*`, `scheduler/*`) under `/tmp/research/`.
Key references: Paper lifecycle/`paper-plugin.yml` docs; Pumpkin plugin
engine docs + "Why We Rewrote Our Plugin API" (WASM rationale); PocketMine
`plugin.yml` manifest docs; LeviLamina docs + LegacyScriptEngine +
levilamina-rust-loader; PowerNukkitX annotation-processor docs; Endstone
README/example plugin; BDS Script API (Bedrock Wiki, before/after events);
wasmtime platform-support/tiers docs (Android tier, Cranelift/Pulley,
fuel/epoch); Extism host-function/PDK docs; RustPython vs PyO3 embedding
comparisons; ext-php-rs embedded-PHP docs; componentize-py/TinyGo WASM
component sizes and limits; Rust native-plugin ABI references
(libloading/abi_stable, no stable Rust ABI). Pumpkin server code is
GPL-3.0 and Endstone Apache-2.0 — this design copies no code from either;
patterns only, as with the existing ARCHITECTURE.md rule.
