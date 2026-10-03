# Phase Notes

Design decisions, guiding references, and self-review outcomes per development phase.

## Phase 12 — Addons: resource + behavior packs, BDS-style (`velors-addons`)

**Delivered:** the addon layer that lets Velors consume Bedrock resource and
behavior packs the way BDS does — the parts that must be correct without a live
client or JS engine, all fully unit-tested:

- **Manifest parsing** (`manifest`): reads `manifest.json` (`format_version`,
  `header` name/description/uuid/semver `version`, `modules`) and classifies a
  pack from its module types — a `resources` module is a resource pack; a `data`
  or `script` module is a behavior pack; `has_script()` flags the Script API.
- **Pack loading + resource serving** (`pack`): `Pack::load` reads a pack folder's
  manifest; `load_all` discovers every pack under a directory, skipping folders
  with no `manifest.json` (BDS's lenient discovery, not an error);
  `data_files` enumerates a behavior pack's JSON deterministically.
  `ResourcePackServing` splits a pack into fixed-size chunks
  (`[resource-packs] max-chunk-size-kb`) with `chunk_count`/`chunk_range`, the
  pack-download sequence the client drives.
- **Data-driven behavior definitions** (`behavior`): parses `minecraft:item`
  (identifier, `max_stack_size`, `minecraft:food` nutrition, component keys),
  `minecraft:block` (identifier + component keys), and
  `minecraft:recipe_furnace`/`_shapeless` into intermediate structs the engine
  compiles into the same registry/ECS structures as vanilla content at load
  time — zero per-tick JSON.
- **Script API tier map** (`script`): the experimental `@minecraft/server` /
  `@minecraft/server-ui` surface tiered exactly as promised — Tier 1 (world,
  events, entities, players basics, the `system` scheduler), Tier 2 (dynamic
  properties, UI forms), everything else unsupported. `resolve` returns the tier
  or a clear error message the JS host throws, naming the exact symbol.

**References followed:** Mojang bedrock-samples + learn.microsoft.com/minecraft/
creator for the canonical `manifest.json` schema, the data-driven
`minecraft:item`/`minecraft:block`/`minecraft:recipe_*` JSON formats, and the
real `@minecraft/server` symbol names; BDS behavior for pack discovery and the
chunked resource-pack download sequence; Dragonfly/PocketMine resource-pack code
for the serving model.

**Key design decisions:**

- **Parse now, compile at load, no per-tick JSON:** every definition parses into
  a plain intermediate struct. The performance rule from the master plan — addon
  content compiles into the same registry/ECS structures as vanilla at load time
  — is honored by keeping this layer pure parsing with no runtime reflection.
- **Lenient discovery like BDS:** a folder without `manifest.json` is skipped,
  not an error, and a missing packs directory yields an empty list — a fresh
  server with no packs just starts.
- **Script API honest + loud:** the tier map is always compiled (the embedded JS
  engine itself is behind a `script-engine` feature); unsupported symbols never
  silently no-op — `resolve` produces an error naming the symbol for the host to
  throw, matching the "unsupported APIs throw with a clear message" requirement.
  GameTest/editor/net are explicitly out of scope for 1.0.
- **Robust parsing:** malformed manifests, unknown recipe forms, and missing
  required fields all return a typed `AddonError` rather than panicking — a bad
  pack disables itself, it never crashes the server.

**Self-review:** correctness — schemas traced to bedrock-samples/creator docs,
recipe slot forms (bare string vs `{item}`) both handled, food/stack defaults
clamped; performance — pure load-time parsing, deterministic sorted file
discovery, no allocation in hot paths (there are none — this is load-time);
memory — definitions are small owned structs dropped after they feed the
registry; API consistency — every module exposes a `parse`/`load` returning
`Result<_, AddonError>`, mirroring the rest of the workspace; extensibility — new
component keys are captured generically (`components: Vec<String>`) so the engine
can grow item/block behavior without reparsing, and new recipe/script symbols are
one match arm each.

**Acceptance (unit-verified):** resource vs behavior classification from
modules; script detection; malformed-manifest failure; food + custom-block +
furnace + shapeless recipe parsing with default/edge cases; pack discovery
skipping non-pack folders and empty/missing directories; resource-pack chunking
(count + ranges + past-the-end + empty pack); the Script API tiers (Tier 1/2
bound, GameTest/net/unknown unsupported with a clear thrown message). 20
`velors-addons` tests; full workspace suite green; clippy -D warnings clean; fmt
clean.

**Project status:** Phase 12 completes the 12-phase plan. All twelve crates
(config, raknet, protocol, nbt, registry, world, worldgen, entity, ai, physics,
inventory, command, player, plugin, pmmp-compat, addons, telemetry) build, test,
clippy-clean, and fmt-clean together.

## Phase 11 — PocketMine compatibility layer (`velors-pmmp-compat`, experimental)

**Delivered:** the compatibility-shim architecture that would run real pmmp PHP
plugins against the native API — the parts that must be correct regardless of
whether a PHP toolchain is present:

- **API coverage map** (`coverage`): the single source of truth for which pmmp
  API surfaces are bridged and at what tier — Tier 1 (events, commands,
  scheduler, chat, player basics), Tier 2 (world & inventory), Tier 3
  (reflection-heavy internals, *unsupported*). Unknown methods default to
  unsupported; the shim never silently accepts a call it doesn't explicitly
  bridge.
- **The bridge** (`bridge`): `Bridge::call` consults the map and either returns
  the tier for the host to dispatch or an `UnsupportedApi` error naming the
  exact method; `event_for` maps pmmp event class names onto native
  `velors_plugin` events; `priority_for` maps pmmp's Bukkit-numbered priorities
  onto the native `EventPriority`. Rejected methods are recorded for the "which
  APIs did this plugin need" loader diagnostics.
- **The loader** (`loader`): discovers plugins and parses the `plugin.yml`
  manifest (name/version/main/api/depend) — enough to identify, order, and
  diagnose plugins with no PHP present. `php_available()` reflects the
  `php-embed` feature.

**References followed:** PocketMine-MP's `PluginBase`/`PluginManager`/
`TaskScheduler`/`CommandMap`/`Player`/`Server` API surface for the method
inventory and tiering; pmmp `plugin.yml` schema for the manifest; pmmp event
class names and Bukkit `EventPriority` numbering for the bridge maps.

**Key design decisions:**

- **Honest scope, feature-gated PHP:** actually embedding PHP needs an
  ext-php-rs build against PHP's embed SAPI (dev headers, a specific PHP build)
  that isn't part of a normal `cargo build`. So the PHP interpreter is behind an
  off-by-default `php-embed` feature and the crate builds/tests without any PHP
  toolchain. The *shim logic* — coverage, bridging, failure reporting, manifest
  parsing — is real and fully tested; the PHP embed is a clearly-marked
  integration point, exactly as the project promises ("runs real PHP plugins on
  a shim; it is not a magic translator").
- **Unsupported means loud, never silent:** every unbridged call returns an
  error naming the method (`UnsupportedApi`), and the bridge accumulates
  rejects so the loader can log precisely what a plugin required — the
  project's non-negotiable "fail with a clear log line naming the missing
  method."
- **Off unless enabled:** `is_enabled` gates the whole layer on
  `[plugins.pocketmine-compat] enabled`, and even then PHP only *runs* if the
  embed feature is compiled in.
- **Bridged onto the native API, not reimplemented:** events/priorities map
  directly onto `velors-plugin` types, so a pmmp plugin's events flow through
  the same bus as native plugins.

**Acceptance (unit-verified):** the coverage tiers (Tier 1/2 supported, Tier 3
+ unknown unsupported); the bridge (supported calls pass, unsupported are
reported with a clear message and recorded, events + priorities map correctly,
unknown event registration is reported); the manifest parser (typical manifest,
inline lists + quotes, missing-field failure, comment handling); and that PHP
is off without the feature. 316 workspace tests; clippy -D warnings clean.

**Known debt (honest and deliberate):** the actual PHP embed — instantiating a
plugin's `Main` class on an ext-php-rs interpreter and marshalling calls across
the FFI boundary — is the `php-embed` integration point, not built here because
it requires a PHP embed-SAPI build this environment doesn't provide; Tier 3
(reflection-heavy) plugins are documented as unsupported and won't work by
design; the `.phar` archive reader and the concrete host dispatch (turning a
bridged Tier 1/2 call into a native effect) attach when the engine's plugin
host lands. Per the project's own honesty requirement, this phase ships the
shim architecture and its guarantees — tiered coverage and loud failure — not a
claim that arbitrary pmmp plugins run today.

**Self-review:** the coverage map, bridge decisions, and failure reporting are
exercised across their boundaries; the crate depends only on `velors-plugin`
and is feature-gated so it can never drag a PHP dependency into a default build;
the scope is stated plainly rather than overclaimed.

## Phase 10 — Plugin API & docs (`velors-plugin`, mdBook)

**Delivered:** the public plugin surface and the documentation book:

- **Typed event bus** (`bus`, `event`): a `Plugin`-facing `EventBus` that
  registers handlers per event type (keyed by `TypeId`) at an `EventPriority`
  (Lowest→Highest, then Monitor), dispatches by downcast, and for cancellable
  events skips later non-`ignore_cancelled` handlers once cancelled.
- **Core events** (`events`): `PlayerJoin`/`PlayerQuit`, cancellable
  `PlayerMove`/`BlockBreak`/`BlockPlace`/`EntityDamage`/`Chat`, and
  observational `ChunkLoad`/`ServerTick`, carrying plain data (ids, positions,
  names) so the crate stays independent of the world/entity crates.
- **Plugin lifecycle** (`plugin`): a `Plugin` trait
  (`on_load`/`on_enable`/`on_disable`) with a `PluginContext` (event bus +
  scheduler), and a `PluginManager` that loads plugins, enables them in
  dependency order (topological, lenient on cycles/missing deps like pmmp), and
  disables in reverse.
- **Tick scheduler** (`scheduler`): `run_later`/`run_repeating`/`cancel` with
  `TaskHandle`s, advanced by `tick()` — the pmmp `TaskScheduler` model.
- **Example plugin** (`examples/welcome.rs`): a tested plugin that rewrites the
  join message, brands the chat format, and schedules an announcement — proving
  a plugin builds against the API with no engine forking.
- **mdBook** (`docs/`): `book.toml` + `src/SUMMARY.md` with Introduction,
  Getting Started, Architecture (crate layout, threading, extension traits),
  Configuration Reference, Plugin Guide (the real event/scheduler API),
  Protocol Notes, and Performance chapters.

**References followed:** Bukkit/Paper + PocketMine event conventions for
priority ordering, cancellation, and `ignore_cancelled`; pmmp `HandlerList` for
the per-type handler model (re-expressed with Rust `TypeId`/downcast instead of
reflection); pmmp `PluginManager`/`TaskScheduler` for the load/enable/disable
lifecycle and the delayed/repeating task model; Bukkit `PluginDescriptionFile`
`depend` for dependency-ordered enabling.

**Key design decisions:**

- **Type-safe events without reflection:** handlers are `FnMut(&mut E)` boxed
  behind a `&mut dyn Any` downcast, so plugins get compile-time-typed events
  and the bus stays a single `HashMap<TypeId, Vec<Handler>>` — no string event
  names, no runtime type errors.
- **Events carry data, not engine handles:** every event is plain data the
  engine fills in and reads back, so `velors-plugin` depends on nothing and the
  concrete world/player/command handles attach to `PluginContext` in the
  integration slice without breaking the event API.
- **Priority + cancellation match Bukkit semantics exactly** so plugin authors'
  intuition transfers: Monitor is observation-only, cancelling stops later
  mutating handlers, `ignore_cancelled` opts a handler back in.
- **API stability from v0.1:** the surface is deliberately small and
  data-oriented so it can stay semver-stable as the engine grows behind it.

**Acceptance (unit-verified):** the example plugin compiles against the API,
receives `PlayerJoinEvent`/`ChatEvent`, and customizes both (the master
prompt's plugin acceptance). Bus tests: priority order, event mutation,
cancellation skipping, `ignore_cancelled`/Monitor still observing, type
isolation. Lifecycle tests: enable registers handlers, dependencies enable
before dependents, disable runs in reverse. Scheduler tests: delayed one-shot
fires at the right tick and drops, repeating fires on its period and stays,
cancellation stops future runs. 302 workspace tests; clippy -D warnings clean.

**Known debt (deliberate):** the dynamic-library plugin ABI (`abi_stable`/
versioned FFI loading of `.so`/`.dll` plugins from `plugins/`) is a wrapper over
this native `Plugin` trait, deferred — native/in-tree plugins work now; the
`PluginContext` gains world/player/inventory/scoreboard/form/command-registration
and packet-interception handles as the engine tick loop that owns the bus lands
(the events and their data are defined; the handles that mutate live state
attach there); metrics/`/timings` output builds on `velors-telemetry` in the
same integration; and the mdBook config chapter is hand-written rather than
generated from the schema (the generator is a later nicety). The plugin API
contract — events, priorities, lifecycle, scheduler — is complete, tested, and
stable.

**Self-review:** the event/priority/cancellation model matches the referenced
Bukkit/pmmp semantics and is exercised across its boundary cases; the crate is
a true leaf (no `velors-*` deps) so it can never entangle the plugin API with
engine internals; the example plugin doubles as an executable spec of the
public surface.

## Phase 9 — Commands & admin (`velors-command`)

**Delivered:** the command engine and the vanilla command set:

- **Argument parser** (`parser`): an `ArgReader` cursor over tokens with target
  selectors (`@a @p @r @e @s` + bare names), coordinates (`~`/`~N` relative,
  `^N` local, absolute) resolved against the sender, and int/float/word/enum/
  greedy-string scalars, all with typed errors.
- **Command engine** (`command`): a `Command` trait, a `Dispatcher` that routes
  by name/alias, checks `PermissionLevel`, and runs the command; plus the
  version-agnostic parameter tree (`CommandData`/`CommandParameter`/`ArgType`
  with soft-enum values) that feeds the `AvailableCommandsPacket` autocomplete
  and `available_for(permission)` (deduped, permission-filtered).
- **Permissions** (`permission`, `sender`): `PermissionLevel` (0 normal → 4
  owner), case-insensitive `OpList`/`Whitelist`/`BanList` stores, and the
  `CommandSender` abstraction (player/console/command block) with a
  `ConsoleSender`.
- **Vanilla commands** (`commands`): gamemode, tp, give, kick, time, weather,
  difficulty, gamerule, list, save, stop, setblock, kill, say — parsing their
  real argument shapes and acting through a `CommandContext` seam.

**References followed:** vanilla Bedrock / pmmp command registrations for the
command names, permission tiers, aliases, and argument shapes; pmmp selector
and coordinate parsers for `@x`/`~`/`^` syntax; BDS op levels (0–4) for
`PermissionLevel`; pmmp `AvailableCommandsPacket` arg-type set for the
`ArgType` model the autocomplete encoder consumes; BDS ops/whitelist/bans
file model for the stores.

**Key design decisions:**

- **The engine is a dependency leaf:** commands act through a `CommandContext`
  trait (set_gamemode/teleport/give/time/…) the server implements, so
  `velors-command` never depends on the world/entity/player crates and stays
  unit-testable with a recording fake context.
- **One source of truth for parse + autocomplete:** a command's `CommandData`
  describes its parameters for the client hint, and its `run` parses the same
  shape from the `ArgReader` — the advertised tree and the runtime parse can't
  drift because they live on the same command.
- **Permission is checked once, centrally** in `dispatch` before the command
  runs, and `available_for` filters the autocomplete by the same level, so a
  player is never shown a command they can't run.
- **Case-insensitive identity** everywhere (ops, whitelist, bans, gamertags)
  matching Bedrock's handling of names.

**Acceptance (unit-verified):** parser (scalars in order, missing/extra-arg
errors, all selectors + names, unknown selector rejected, coordinate forms +
resolution, case-insensitive enums, greedy rest); engine (dispatch runs a
command + alias, unknown-command error, permission enforced, `available_for`
filters + dedupes); the full vanilla set registers (16 names incl. aliases)
and each command's parsing/effect is tested against a recording context
(gamemode defaults target to sender + maps mode, tp resolves `~` from the
sender, give's optional count, time presets + numbers, difficulty→id,
setblock floors coords, save/stop/list, and bad-argument rejection);
permission stores (op levels + default, whitelist membership, bans with
reasons). 288 workspace tests; clippy -D warnings clean.

**Known debt (deliberate):** the `AvailableCommandsPacket` *wire* encoder (the
enum/value/postfix tables and per-overload param encoding) is the remaining
slice — the `CommandData` tree it consumes is complete and tested; selector
*resolution* against the live entity set (turning `@e[...]` into entities) and
selector filter arguments (`[type=,r=,name=]`) are follow-ups (the selector
*syntax* parses now); `kill` acknowledges but defers the entity-layer kill to
the tick loop; ban/whitelist/op *commands* (`/ban`, `/whitelist`, `/op`) and
JSON persistence of the stores wire in with the player registry; and the
`CommandContext` is implemented by the engine in a later integration pass. The
parsing, dispatch, permission, and command logic are complete and tested; the
network encode and live entity resolution are the integration remainder.

**Self-review:** every command name, permission tier, and argument shape
traces to vanilla/pmmp; the parser and dispatcher are exercised against their
boundary cases; the crate is a leaf (only `thiserror`), so the server composes
it by implementing `CommandContext` and `CommandSender` without any dependency
inversion problems.

## Phase 8 — Mob AI (`velors-ai`: goals, A* pathfinding, spawning)

**Delivered:** the mob-AI foundation as a leaf crate over `velors-entity`:

- **A* pathfinding** (`pathfind`): `find_path` over a `NavGrid` trait
  (`is_passable`/`is_solid`/`can_stand`), exploring 4-connected neighbors with
  one-block step-up and up-to-3-block step-down, a binary-heap open set keyed
  on integer `f = g + h` (h tie-break for straight paths) and a visit cap.
- **Goal system** (`goal`): a synchronous `Goal` trait
  (`controls`/`can_start`/`should_continue`/`start`/`tick`/`stop`) and a
  `GoalSelector` that starts the highest-priority goal whose `Control` bits
  (MOVE/LOOK/JUMP/TARGET) are free, preempting lower-priority goals that share
  a control.
- **Two-selector AI** (`behavior`): `MobAi` runs a **target selector** then a
  **goal selector** (vanilla's split), so a mob acquires a target and acts on
  it in the same tick.
- **Goals** (`goals`): wander, target-nearest-player, melee-attack (approach +
  reach-gated cooldown swings), look-at-target.
- **Mob set** (`mob`): zombie/skeleton/creeper/cow/pig with health, speed,
  box, hostility, follow range, attack damage, plus `MobState` (the scratch
  goals mutate: position, target, per-tick move/look/attack intents, a
  deterministic xorshift for wander).
- **Spawn rules** (`spawn`): `can_spawn` — hostiles at block light ≤ 7 on a
  solid floor, animals at light ≥ 7 on grass, gated by `[spawn-limits]`
  per-category caps.

**References followed:** Paper/Pumpkin `GoalSelector`/`Goal` for the
priority + control-exclusivity model and the target/goal-selector split;
Pumpkin `walk_node_evaluator`/vanilla `NodeEvaluator` for the stand-ability
queries and step-up/step-down neighbor generation; vanilla `MeleeAttackGoal`/
`WanderAroundGoal`/`NearestAttackableTargetGoal` for the concrete goals;
vanilla Bedrock spawn rules (wiki.bedrock.dev, pmmp) for the light/floor
thresholds; pmmp `[spawn-limits]` defaults for the caps.

**Key design decisions:**

- **Synchronous goals, not async:** Pumpkin's goals are `async` futures;
  Velors's tick model is a synchronous per-tick pass, so `Goal` is a plain
  trait — simpler, allocation-free per tick, and `Send` for cross-thread mob
  ticking.
- **Two selectors fix the same-tick ordering bug:** a single selector kept a
  wander goal (holding MOVE) alive through the stop phase before targeting
  resolved, blocking the chase for a tick. Splitting targeting into its own
  selector that ticks first matches vanilla and makes acquisition instant — a
  bug found and fixed by the end-to-end chase test.
- **Pathfinder is world-agnostic:** it queries a `NavGrid` trait, so it is
  fully unit-testable against hand-built grids and the world crate implements
  the trait later without the pathfinder depending on it.
- **AI writes intents, doesn't move:** goals set `move_intent`/`look_at`/
  `attack` on `MobState`; the tick loop applies them through `velors-physics`,
  keeping AI decisions and physics execution cleanly separated (and `velors-ai`
  free of a physics dependency).
- **Everything is gated by `[entities]` at the tick-loop level** (`mob-ai`,
  `mob-spawning`), per the config contract — the crate provides the mechanism,
  the loop provides the on/off.

**Acceptance (unit-verified):** pathfinding (straight line, route around a
wall, step up a rise, unreachable → None, off-ground start → None, singleton
path, visit-limit); goal selector (priority wins a shared control, disjoint
controls run together, blocked goal stays idle); end-to-end (a zombie
wanders, then acquires and chases a visible player in one tick, then drops a
lost target and returns to wandering); goals (wander only when untargeted,
targeting only for in-range hostiles, melee reach + cooldown); spawn rules
(monsters in dark, animals on lit grass, caps, no-floor/no-space, categories).
263 workspace tests; clippy -D warnings clean.

**Known debt (deliberate):** the pathfinder is 4-connected (no diagonals) and
uses full-cube stand queries (sub-cube shapes come with the block-shape
table); path *following* (turning a `Path` into per-tick `MoveIntent`s with
node advancement) and the mob tick loop that spawns mobs, feeds
`visible_player`, and applies intents through `velors-physics` land with the
Phase 8 engine wiring; ranged (skeleton bow) and special (creeper ignite/
explode) behaviors are stubbed as melee/none for now; breeding, panic, and
avoidance goals, and the AddActor/MoveActor packet emission, are follow-ups.
The AI *decision* logic is complete and tested; the per-tick driver that runs
it against live entities is the remaining integration.

**Self-review:** every constant (mob stats, spawn light levels, caps,
attack cooldown) traces to a named reference; the pathfinder and selector are
exercised against their boundary cases; the same-tick targeting bug was caught
by a behavioral test and fixed structurally, not patched. The crate depends
only on `velors-entity` types, so the tick loop composes AI + physics freely.

## Phase 7 — Physics, movement & PvP (`velors-physics`)

**Delivered:** the server-authoritative motion and combat math, as pure
functions over entity components:

- **AABB collision** (`aabb`): `Aabb` boxes (entity/block constructors),
  per-axis motion clipping, and `move_box` — the vanilla clip-Y-then-X-then-Z
  sweep that stops an entity at a surface and slides it along walls, reporting
  `on_ground`/`collided`.
- **Motion integration** (`movement`): `apply_motion` applies gravity, drag,
  and friction per tick with per-entity `MotionProfile`s (living 0.08/0.02,
  item 0.04/0.02, projectile 0.05/0.01 drag-before-gravity), plus ground
  friction so ice/soul-sand behave.
- **Combat** (`combat`): `apply_knockback` (normalize push, halve motion, add
  force + upward force clamped to the vertical limit, knockback resistance),
  `apply_armor` (points × 4%), `apply_enchantment_protection` (EPF capped at
  80%), and `AttackCooldown` (10-tick window with the "only a stronger hit
  re-lands, for the excess" rule).
- **Anti-cheat** (`anticheat`): `validate_move` (horizontal speed envelope +
  vertical tolerance, flight bypass) returning Accept/Correct, and
  `within_reach` for attack-distance validation.

**References followed:** PocketMine `Entity::tryChangeMovement` for the
gravity/drag/friction order and the drag-before/after-gravity split;
`getInitialGravity`/`getInitialDragMultiplier` for the per-entity constants;
`Living::knockBack` for the knockback vector math and `DEFAULT_KNOCKBACK_FORCE`
/`VERTICAL_LIMIT` (0.4/0.4); `Living::applyDamageModifiers` for the
`points * 0.04` pre-1.9 armor model and enchantment-protection cap;
`Living::attack`/`attackTime` for the cooldown + greater-damage-overrides
rule; the vanilla `AxisAlignedBB` move-and-clip model for collision; and
PocketMine's server-authoritative movement checks for the validation envelope
(thresholds mapped from `[anticheat]` / `[physics]` config).

**Key design decisions:**

- **Pure functions, not an Entity god-object:** every routine takes plain
  components (`&mut Velocity`, `Position`, `Aabb`) so the Phase 8 tick loop can
  call them over hecs queries without the physics crate owning entity state —
  keeps `velors-physics` a leaf that depends only on `velors-entity` types.
- **Server-authoritative worst case for anti-cheat/enchant:** where vanilla
  rolls RNG (knockback-resistance chance, enchant-protection roll), Velors uses
  the deterministic bound the caller resolves or the attacker's worst case, so
  combat is reproducible and can't be desynced by client RNG.
- **Clip order matches vanilla exactly** (Y first) so standing-on-edge and
  wall-slide behavior reproduces vanilla; `on_ground` is derived from Y being
  clipped on a downward move, the same signal pmmp uses for friction.

**Acceptance (unit-verified):** collision (land on floor clipped to the gap,
wall blocks X but slides Z, free motion unclipped, strict intersection);
motion (gravity pulls down, disabled-gravity drag-only, ground vs air
friction, projectile drag-before-gravity); combat (knockback pushes away+up,
vertical clamp, full-resistance cancel, armor 4%/point, enchant cap, cooldown
blocks weak re-hits / lets stronger through / expires); anti-cheat (walk
accepted, speed-teleport corrected, jump within tolerance, flight bypass,
reach bound). 238 workspace tests; clippy -D warnings clean.

**Known debt (deliberate):** step-up over 0.5-block ledges (STEP_CLIP) is not
yet applied in `move_box` (flat-ground and wall cases are complete); block
collision boxes are full cubes only (slabs/stairs/fences have vanilla
sub-boxes to add with the block-shape table); projectile ray-vs-entity hit
detection and the projectile entities themselves land with the Phase 8 tick
loop that spawns and moves them; fall damage, fire/lava/drowning damage
sources, and potion/effect modifiers are follow-ups; and the wiring of these
functions into a live two-player fight waits on the tick loop and the
player↔`EntityWorld` hookup (Phase 8). The math and validation are complete
and tested; only the per-tick driver that calls them is pending.

**Self-review:** every constant (gravity, drag, knockback force/limit, armor
factor, cooldown length) traces to a named pmmp source; the collision sweep is
tested against the three canonical cases (floor, wall-slide, free); combat and
anti-cheat cover the accept/reject boundaries. The crate is a dependency leaf
(only `velors-entity`), so the tick loop can compose it freely.

## Phase 6 — Entities, items & inventories (`velors-entity`, `velors-inventory`, item table)

**Delivered:** the ECS entity core and the server-side inventory model, plus
the item registry wired into StartGame so the client receives a real item
table. New crates:

- **`velors-registry::item`** — the full 1.21.50 item table (1788 items,
  vendored gzipped minecraft-data `items.json`): string id ↔ network numeric
  id, max stack size, and the StartGame `ItemTypeEntry` list. StartGame now
  carries and encodes this table (was an empty count).
- **`velors-inventory`** — `ItemStack` with vanilla stacking rules (id + meta
  + NBT gate merges, capped at the item's max stack); `Inventory` slot store
  with merge-then-fill `add`; the `ContainerType` set covering every vanilla
  UI (chest, workbench, furnace family, anvil, grindstone, enchanting,
  smithing, loom, stonecutter, cartography, brewing, beacon, trading,
  dispenser/dropper/hopper, ...) with server-side slot counts;
  `PlayerInventory` (36 main incl. hotbar, 4 armor, offhand, cursor);
  `RecipeBook` with shaped/shapeless matching (bootstrap vanilla recipes);
  and the `TransactionContext` engine that applies `ItemStackRequest`-style
  actions (take/place/swap/drop/destroy/craft) atomically — validated on a
  scratch copy, committed only if every action succeeds.
- **`velors-entity`** — hecs-backed ECS: components (position, velocity,
  rotation, health, kind, network ids), the `EntityMetadata` map (flags +
  typed properties, deterministic wire order), `EntityWorld` (id allocation +
  spawn/despawn broadcast queues), and dropped-`ItemEntity` behavior (pickup
  delay, despawn lifetime, same-stack merging).

**References followed:** pmmp `ItemTypeDictionary`/`ItemTypeEntry` for the
item table wire form (string id, LE i16 numeric id, component bool) and the
"server table defines session item ids since 1.16.100" mechanic; pmmp
`Item::canStackWith` + `Inventory` for stacking/merge rules; pmmp
`WindowTypes` for the `ContainerType` ids; pmmp `ShapedRecipe`/`ShapelessRecipe`
for the recipe model and offset matching; pmmp inventory-transaction executor
for the atomic action model; pmmp `ItemStackRequestActionType` for the action
set; pmmp `ItemEntity` for drop pickup/merge/despawn; Dragonfly's data-oriented
entity model for the component split; pmmp `EntityMetadataProperties`/`Flags`
for metadata ids. hecs provides archetypal component storage.

**Key design decisions:**

- **ItemStack is not `Option`:** the empty stack (air, count 0) is a valid
  value, so slots are always a stack and merge/split math needs no
  special-casing — the same choice pmmp/Dragonfly make.
- **Transactions are all-or-nothing:** `apply` runs the action list against a
  clone and commits only on full success, so a rejected `ItemStackRequest`
  never leaves a half-applied inventory — matching Bedrock's
  server-authoritative model where the server echoes the authoritative result.
- **The item table is data, not code:** built from the registry and attached
  to StartGame by the spawn layer; velors-protocol defines only the wire type.
  minecraft-data has no 1.21.50 item dump, so 1.21.60's (the nearest) is
  vendored, documented in the module header — item ids are stable across these
  point releases and the client maps by string name regardless.
- **hecs over bevy_ecs:** hecs is a lightweight archetypal ECS with no
  scheduler/plugin machinery Velors would fight; the `EntityWorld` wrapper
  adds exactly the server concerns (Bedrock ids, spawn/despawn queues) hecs
  omits, keeping the door open to a heavier ECS later behind the same wrapper.
- **`ContainerType` enumerates every UI now** (with slot counts) even though
  per-UI processing is progressive, so the window-open and transaction-routing
  surfaces exist for all of them and later passes fill in behavior without
  reshaping the API.

**Acceptance (unit-verified — no live client loop):** stacking (cap, id/meta/
tag gates, unstackables), inventory add/merge/overflow, player layout + hand
selection, shaped/shapeless recipe matching at offsets with exact-footprint
rejection, and the transaction engine (merge move, incompatible-slot atomic
failure, swap, drop→world, insufficient-count rejection, craft consumes grid
+ fills cursor, no-recipe/bad-slot errors). Entity spawn/despawn id allocation
and broadcast queues, metadata flag packing + sorted entries, item-entity
pickup/despawn/merge. Live smoke: the binary boots with the ~85 KB item table
in StartGame and answers the MOTD ping. 217 workspace tests; clippy
-D warnings clean.

**Known debt (deliberate, honest):** this phase builds the *model and
foundation*, not every UI's live behavior. Not yet done: the
`ItemStackRequest`/`ItemStackResponse` **wire** decode/encode (the internal
action engine is complete; mapping packets onto it is the next slice); item
*behavior* beyond stacking (durability, food/consumption, tool tiers, armor
values, enchantment effects); per-UI processing (furnace smelting timers,
anvil/enchanting cost formulas, brewing, beacon effects, villager trades,
loom/stonecutter/cartography outputs); the full vanilla recipe set (only
bootstrap recipes — planks, sticks, table, chest, furnace — are registered;
the rest is a data-driven load in a later pass); block/tile entities
(chests persisting contents) and entity↔chunk spatial indexing; AddActor/
SetActorData packet encoding (metadata + components exist; the packets land
with the entity broadcast in Phase 7/8); and hooking players/mobs into the
`EntityWorld` at spawn (the tick loop that owns it arrives with physics).

**Self-review:** every item id, stack size, container id, and metadata id
traces to a named reference; the inventory and transaction logic is exercised
by focused unit tests including the atomic-rollback and conservation cases; the
crates are layered without cycles (registry ← inventory ← entity), and
velors-protocol gained only the wire `ItemTypeEntry`, keeping game data out of
the protocol layer. The scope honestly stops at a correct, tested foundation
rather than emitting unverifiable per-UI behavior, per the "real logic only"
bar.

## Phase 5 — World generation (`velors-world::generator`: terrain, biomes, features)

**Delivered:** the `vanilla`, `flat`, and `void` generators behind the
[`ChunkGenerator`] trait and a `create(id, settings)` factory, wired into
`World` (config `[world.generation]` selects the generator; disabled →
ephemeral, never-persisted void). The `vanilla` generator produces classic
3D-density terrain: a 5×33×5 noise lattice from three octave-Perlin fields,
biome base-height/variation blending over a 5×5 neighborhood, depth-noise
perturbation, trilinear expansion to blocks, sea filling to y 62, biome
surface cover (grass/dirt, sand/sandstone, gravel floors), noise-carved
caves, ore veins, deepslate below y 0, and a faded bedrock floor. Nine
biomes (deep ocean → extreme hills) are chosen by a temperature/rainfall +
continentalness noise table. Generation is pure per `(seed, x, z)` and runs
across worker threads via `World::preload`, invoked at join and on radius
growth from the spawn sequence.

**References followed:** Nukkit `Normal` generator (GPL-3.0; itself the
classic vanilla pipeline "originally adapted from PocketMine-MP") for the
density-lattice math, biome-weight smoothing, and depth-noise curve;
Nukkit `NoiseGeneratorImprovedF`/`NoiseGeneratorOctavesF` for the
permutation-table improved-Perlin noise and octave stacking; Nukkit
`NukkitRandom` (CRC-32-seeded LCG) re-implemented bit-compatibly so noise
tables are deterministic; Nukkit `OreType::spawn` for the rotated-ellipsoid
ore vein shape and its `Normal` ore table (counts/sizes/ranges); Nukkit
`EnumBiome` for the Bedrock biome ids and the per-biome height constants;
Nukkit `PopulatorBedrock` for the bedrock-fade floor.

**Key design decisions:**

- **`ChunkGenerator` is a `Send + Sync` trait** with stateless generators, so
  a single generator instance generates any number of chunks concurrently;
  `World::preload` fans a missing-chunk ring across N threads via
  `std::thread::scope` (no rayon dependency needed yet). A test proves
  parallel output is byte-identical to serial.
- **Own RNG, not `rand`:** worldgen determinism requires a fixed algorithm
  across releases, so `WorldRandom` ports NukkitRandom exactly (CRC-32 seed
  diffusion verified against the standard test vector). Noise octaves consume
  it in a fixed construction order.
- **Modern height range adaptation:** the classic pipeline generates y 0..256;
  Velors keeps that terrain band and fills y -64..0 with deepslate plus the
  bedrock fade at the floor, documented in the module header as a deliberate
  extension (no reference generates the extended range the classic way).
- **Biome selection is Velors's own** two-noise table (the reference's
  `BiomeSelector` uses a different Voronoi scheme); marked as such in the
  module doc rather than presented as a vanilla match.
- **The stored seed wins over config** once a world exists: `World::open`
  reads `level.dat`'s seed and builds the generator from it, so a world never
  changes shape because someone edited `[world] seed` after first run.
- **`flat` = the classic `2;7,2x3,2;1` preset** at the bottom of the modern
  range (grass at y -61); `void` keeps the spawn platform. Both resolve their
  block states once at construction.

**Acceptance:** determinism tests (same seed → byte-identical chunks at
several coordinates; different seeds differ) for the noise, the RNG, and the
full generator; a chunk-border-continuity test (terrain solidity continues
across the shared edge); a coherence test (bedrock floor, deepslate depths,
findable surface, air sky); a feature-toggle test (caves/ores off changes
output). Throughput: ~570 chunks/sec single-threaded in release (81-chunk
spawn ring ≈140 ms serial, less in parallel) — an ignored `chunks_per_second`
measurement prints it. Live smoke: the binary boots with
`[world.generation] generator = "vanilla"`, hashes a text seed
deterministically, and logs the world ready with its generator id.

**Known debt (deliberate):** no structures yet (villages/mineshafts/
strongholds — the `structures` toggle is plumbed and reserved so world
options don't change shape when they land); no trees/vegetation/decoration
populators (grass, flowers, ponds) — surface cover only; no Nether/End
dimensions; caves are noise "cheese" caves only (no ravines or spaghetti
tunnels); rivers are marked by biome id under water but not carved as
channels; ice/snow surfaces for freezing biomes are id-only, not block
placement. `preload` uses raw scoped threads — the Phase 6 tick loop will
own a shared generation pool.

**Self-review:** every noise constant, biome height, and ore parameter traces
to a named Nukkit source file; the RNG and noise are verified bit-stable and
seam-continuous; the generator trait keeps velors-world independent of the
config crate (the binary maps `[world.generation]` → `GenerationOptions`).
Correctness of the *look* of terrain can only be fully judged against a live
client (no automated way to assert "coherent"), so the tests assert the
invariants that must hold (determinism, seams, floor, surface presence)
rather than exact block values.

## Phase 4 — World storage (`velors-world` LevelDB, block edits, persistence)

**Delivered:** the disk side of the world. `velors-registry` gained the full
1.21.50 block-state table (15 162 states, vendored gzipped minecraft-data
`blockStates.json`; palette index = runtime id; canonical `name[states]` key
for reverse lookup). `velors-world` gained the Mojang-flavored LevelDB
(rusty-leveldb + zlib/zlib-raw compressors registered at ids 2/4), the chunk
record keys, the disk subchunk codec (v9 with LittleEndian-NBT block
palettes), `Data3D` biome encode/decode with the repeat marker, `level.dat`
(version-10 header + LE NBT, foreign fields preserved), and a `World` with
cached chunks, dirty tracking, void generation, block get/set, and batched
saves. `velors-protocol` gained `UpdateBlock`, `PlayerAction`,
`InventoryTransaction` (all five transaction-data variants, legacy item-stack
wrapper), and the session/spawn layer now streams chunks from the shared
`World` and applies block breaking/placement with `UpdateBlock` corrections.
The binary opens `worlds/<name>`, autosaves per `[world.autosave]`, and saves
on shutdown.

**References followed:** pmmp `ChunkDataKey`/`LevelDB.php` + dragonfly
`mcdb/keys.go`/`db.go` for the record-key layout (LE x, LE z, optional LE
dimension, tag byte; subchunk key carries the truncated signed section byte);
pmmp `serializeBlockPalette`/`deserializeBlockPalette` + dragonfly
`diskEncoding` for the disk paletted storage (`bits << 1` header, LE u32
palette count, NBT `{name, states, version}` entries); dragonfly
`leveldat` + pmmp `WorldDataVersions` (STORAGE = 10) for level.dat; the
leveldb-mcpe fork's `zlib_compressor.h` (via Amulet's maintained mirror, the
Mojang repo 404s) for the compressor `SERIALIZE_ID`s 2/4; BedrockProtocol
tag `35.0.3+bedrock-1.21.50` — checked out explicitly, since master tracks a
newer protocol — for `UpdateBlock`/`PlayerAction`/`InventoryTransaction`/item
stack wire formats; Nukkit `BlockFace` for face→offset vectors.

**Key design decisions:**

- **Reference disagreements resolved and documented in code:** finalization is
  written LE u32 = 2 (dragonfly documents vanilla; pmmp writes one byte) and
  read at either width; subchunks are written v9 like vanilla/dragonfly (pmmp
  writes v8) and read at v1/v8/v9; chunk version is 41 (`v1_21_40`, the
  current version for 1.21.50 — pmmp master's 42 is for 1.21.120).
- **`rusty_leveldb::DB` is single-threaded (`Rc` inside), so the database runs
  on a dedicated thread** behind a command channel; the `Db` handle is
  `Send + Clone`, which keeps `World` shareable across session tasks now and
  drops cleanly into the Phase 6 tick thread.
- **Unknown disk block states resolve to `info_update`** (the vanilla
  "update!" block) instead of failing the chunk — pmmp's behavior; corrupt
  records and unsupported legacy versions produce typed `WorldError`s, never
  panics.
- **Fixed two latent Phase 3 wire bugs found by reading the 1.21.50 tag:**
  `BlockPos` y is the raw two's-complement bits as unsigned VarInt (the old
  `max(0)` clamp corrupted y < 0), and `NetworkChunkPublisherUpdate` uses the
  all-ZigZag *signed* block position.
- **Block edits ride the legacy flow** (`PlayerAction` predict/creative
  destroy + `UseItem` click/break) matching our StartGame settings; the reply
  is always the server's resulting state, so rejected predictions roll back
  client-side. Placement offsets by the clicked face; occupied targets are
  re-asserted.
- Saves are per-chunk write batches (version + subchunks + Data3D +
  finalization); all-air sections delete their record like pmmp. Dirty flags
  clear only after the flush succeeds.

**Acceptance:** `blocks_persist_across_a_reopen` proves the full loop — open a
world directory, edit blocks (including negative y and breaking generated
platform blocks), save, reopen, and read the same states back through the real
LevelDB with zlib-raw blocks. Spawn tests prove breaking/placing produce
correct `UpdateBlock`s and mutate the world. Live smoke test: the binary
creates `worlds/world/` with a valid version-10 `level.dat` (verified
byte-level) and a LevelDB, logs the seed, answers the MOTD ping, and saves on
shutdown.

**Known debt (deliberate):** extra subchunk storage layers (waterlogging) are
decoded but dropped until liquids land; legacy pre-paletted subchunks (< v8
worlds from 1.2-era saves) are rejected with a typed error rather than
migrated; block entities/entities records are keyed but not yet read (Phase
6); `PredictDestroyBlock` breaks without survival timing/tool checks (Phase
7); multi-session `UpdateBlock` broadcast waits for the player registry
(Phase 6); the pmmp "CustomItemAPI borked 0-bpb palette" quirk is rejected as
corrupt rather than repaired.

**Self-review:** every constant in the storage path traces to a named
reference file; the codecs are exercised against independent decoders or
byte-level fixtures; malformed input tests cover truncation, bogus versions,
absurd lengths, and unknown states. The `tokio::sync::Mutex<World>` is a
Phase 4 simplification — chunk loads briefly block the session task holding
the lock; the Phase 6 tick loop takes ownership of world scheduling and
removes that contention point.

## Phase 3 — Join the void (`velors-nbt`, `velors-registry`, `velors-world`, spawn)

**Delivered:** everything between login completion and a client standing in a
world — StartGame with correct registries, the biome definition list, creative
content, chunk streaming with radius negotiation, and the spawn handshake. New
crates: `velors-nbt` (both Bedrock NBT variants), `velors-registry` (1.21.50
block/biome constants + the canonical biome table), `velors-world` (paletted
sections, chunk columns, `LevelChunk` payload encoding).

**References followed:** minecraft-data's 1.21.50 dump for every packet layout
(StartGame's 79 fields extracted field-by-field, never from memory); dragonfly/
gophertunnel `encodePalettedStorage` + `chunk.Encode` for the exact paletted
storage and subchunk-v9 formats; pmmp NBT serializers for both NBT variants;
pmmp `NetworkSession::beginSpawnSequence` for the packet order; GeyserMC's
`biome_definitions.dat` (MIT) served verbatim as the biome registry; block
runtime ids (air 11996, stone 2403, …) looked up in the canonical 1.21.50
palette, not guessed.

**Key design decisions:**

- **NBT compounds are `BTreeMap`s** — deterministic encoding for the StartGame
  palette checksum and future save-diffing, tested by a key-order test.
- **`Section` is the one paletted-storage type** for blocks *and* biomes; its
  tests decode the wire format independently (bit-packing round-trips at every
  palette width, uniform single-value fast path).
- **StartGame is built, not configured**: `StartGame::for_world` takes the few
  world-varying fields; the other ~70 carry vanilla defaults, with the wire
  order tested by full encode/decode round-trip.
- **Spawn is a small state machine** (`SpawnSequence`): the initial burst
  (StartGame → registries → publisher update → 81 void chunks → PlayerSpawn),
  then `RequestChunkRadius` clamped to `server.view-distance` (streaming the
  wider ring on growth) and `SetLocalPlayerAsInitialized` tracking. Unknown
  post-login packets are ignored, never fatal.
- The void world has a stone platform at spawn so the player doesn't fall
  forever; Phase 4's world storage replaces the whole chunk source.

**Forward-aware:** `Chunk`/`Section` are the same structures Phase 4 will decode
LevelDB subchunks into and Phase 5's generator will fill; `velors-nbt`'s
LittleEndian variant exists now because world storage needs it; the spawn
sequence reads the granted radius from config exactly where the real chunk
pipeline will hook in.

**Acceptance:** at the protocol level — StartGame reflects config
(gamemode/gamerules), the spawn burst is ordered correctly, radius requests are
clamped/acknowledged/streamed, and chunk payloads decode bit-exactly in tests
(118 workspace tests green). Live client verification ("fly around, chunks
stream by distance") is the user-side check this phase's wire formats are built
to satisfy.

**Self-review:** correctness — the paletted-storage tests decode the encoding
independently rather than trusting the encoder; the biome blob decoding through
velors-nbt cross-validates both. Performance — chunk encode is allocation-lean
(one Vec per payload); the 81-chunk burst reuses nothing yet (chunk cache lands
with `[chunks] compression-cache` wiring in Phase 4). Memory — NBT depth/length
caps; sections are 8 KiB fixed. Debt noted: `LevelChunk` blob-cache path
unimplemented (cache_enabled always false, as pmmp defaults); creative content
empty until the item registry (Phase 6); block-palette checksum sent as 0
(skip), to be computed when the full palette table lands in Phase 4.

## Phase 2 — Login & session (`velors-protocol` codecs, `velors-player`)

**Delivered:** the full pre-game pipeline — batch framing, compression
negotiation, certificate-chain login verification, the ECDH→AES encryption
handshake, the resource-pack sequence, and PlayStatus — wired into the server
binary so a connection now runs a real login instead of being held open. The
WaterdogPE proxy path is designed in (not bolted on): `Session::new_proxied`
trusts upstream Xbox auth and drops downstream encryption, matching WaterdogPE's
default transport, gated by the `[network.proxy]` trusted-IP allowlist.

**References followed:** pmmp/BedrockProtocol + minecraft-data's 1.21.50 dump for
every packet layout (protocol 766); gophertunnel for the encryption scheme
(AES-256-CTR + SHA-256 trailer, key = `SHA256(salt‖ECDH)`) and login parse;
pmmp `ProcessLegacyLoginTask`/`AuthJwtHelper` for chain verification (Mojang root
anchor, ES384, chain-key continuity, 60s clock drift); pmmp `NetworkSession` for
the login→handshake→pack→success ordering; bedrock-rs `bedrock_network` for the
compression method-id framing.

**bedrock-rs usage protocol:** bedrock-rs provides these primitives, but its
protocol crate targets other versions and its codecs are macro-generated against
its own type system. Per the protocol, the *behavior* was reused (compression
framing, encryption math, batch layout — each credited in module docs) while the
1.21.50 packet definitions and the login state machine were written against the
authoritative pmmp/minecraft-data references, since that is the feature surface
Velors must match.

**Key design decisions:**

- **Sans-I/O login state machine.** `LoginSequence` consumes decoded packets and
  emits an ordered `LoginAction` list (`Send`, `EnableCompression`,
  `EnableEncryption`, `Complete`, `Disconnect`); the `Session` driver applies
  them, flushing queued sends *before* each codec transition so a packet is never
  retroactively re-encoded. This is what makes the tricky ordering correct: the
  last uncompressed packet is NetworkSettings, and ServerToClientHandshake goes
  out unencrypted immediately before encryption turns on.
- **Malformed input never panics.** Every decode failure or out-of-sequence
  packet becomes a `Disconnect` action with a logged reason; length prefixes are
  capped, VarInts are width-bounded, and decompression is size-capped — the
  packet-robustness rule holds from the first byte.
- **Pluggable trust anchor.** `verify_login_chain` takes a `TrustAnchor`
  (Mojang for production, a custom key for the proxy path or tests), so the same
  verified path serves direct and proxied clients and stays unit-testable without
  Mojang's live keys.
- **Version constants stay centralized.** NetworkSettings/Login/PlayStatus all
  read `velors_protocol::version`; a protocol bump still touches one file.

**Forward-aware:** the `GamePacket` trait + header codec are the extension point
for every world/gameplay packet in later phases; `SessionOutcome::Complete`
hands Phase 3 the `VerifiedLogin` to build the player from; the codec's
compression/encryption state is exactly what StartGame and chunk packets will
flow through unchanged.

**Acceptance verified:** the login flow is driven end-to-end by a scripted client
in tests — a full unencrypted login, a full **encrypted** login (real P-384 ECDH
on both sides, AES round-tripping every post-handshake packet), Mojang-anchor
rejection of a self-rooted chain, and the outdated-client PlayStatus path — plus
codec round-trips (raw/compressed/encrypted), tampering rejection, and the crypto
unit tests (chain forgery/expiry/substitution, trailer tampering, handshake
interop). 96 workspace tests green; the live binary still serves its MOTD and now
logs real login completions. *(Reaching the client's "Building terrain" screen
also needs StartGame, which is Phase 3; Phase 2 delivers everything up to that
handoff.)*

**Self-review:** correctness — the encrypted end-to-end test is the strongest
signal: independent client/server crypto that must agree bit-for-bit or every
packet fails. Performance — login is a once-per-session cost; the hot per-packet
path is buffer moves (no clones of packet bodies through the codec). Memory —
all inbound lengths capped (string, batch count, packet size, decompressed size,
chain length). API — `Session` is a 4-method surface; the login internals are
private. Extensibility — new packets implement one trait; the proxy path and
custom anchors already have seams. Debt noted: skin/client-data claims are
verified but not yet parsed into a player profile (Phase 3/6); pack *chunk*
serving is deferred to Phase 12 (we serve zero packs, so clients reach
"have all" directly).

## Phase 1 — RakNet transport (`velors-raknet`)

**Delivered:** the full RakNet 11 transport — offline handshake (unconnected
ping/pong with MCPE MOTD, open connection 1/2 with MTU negotiation), frame sets,
ACK/NAK, all reliability/ordering/sequencing modes, split packets, congestion
control, keepalive, timeouts — plus tokio drivers (listener + per-connection
tasks) and MOTD wiring in the server binary.

**bedrock-rs usage protocol applied:** bedrock-rs delegates RakNet to its sibling
`raknet`/`raknet-tokio` crates (Apache-2.0). Per the "fix, don't abandon" rule the
crates were **vendored** into `velors-raknet` (commit `798654f`, license retained)
rather than depended on by git URL, because correctness fixes were needed *inside*
the state machines. RakLib and go-raknet were the behavioral authorities for every
fix; each is listed in the crate-root doc comment. The fixes found by review:

- ACK/NAK ranges decoded exclusively → last sequence of every range silently
  dropped (permanent retransmissions). Now inclusive + expansion cap.
- Keepalive `ConnectedPing` was serialized but never sent.
- Late datagrams rewound the receive window → spurious NAK storms. The window is
  now monotonic with a seen-set; duplicates are re-ACKed and dropped.
- No reliable-index dedup → reliable frames could deliver twice. Added the
  RakLib-style reliable window; stale sequenced frames are dropped instead of
  corrupting the sequence index.
- Split reassembly was unbounded (memory DoS) → part-count and concurrent-split
  caps, malformed split headers error out.
- Same-sequence retransmits double-counted congestion in-flight bytes, starving
  the send window over time → retransmits now repackage frames into new
  datagrams with truthful accounting (Karn's rule on RTT sampling).
- `max_connections` was stored but never enforced → NoFreeIncomingConnections;
  duplicate handshakes from connected peers → AlreadyConnected; half-open
  retries get reply2 idempotently; per-IP session caps; offline packet flood
  blocking; half-open handshake pruning.
- Closed sessions were never removed from the server's address map → the same
  address could never reconnect (fatal for WaterdogPE transfers). The io driver
  now feeds session-closed events back to the server state machine.

**Forward-aware:** `RakConnection` delivers opaque reliable byte buffers — exactly
what Phase 2's batch/compression/login layer consumes; the MOTD refresh loop reads
a shared online-player counter the session layer will own; `[network]` config
(mtu, timeout, per-IP caps) already drives the listener.

**Acceptance verified:** 59 tests green including a real-UDP full handshake +
reliable echo (with split reassembly both directions) and an unconnected
ping/pong; live check against the running binary returned
`MCPE;A Velors Server;766;1.21.50;0;100;<guid>;velors.dev;Survival;1;<port>;0;` —
the string a Bedrock client's server list renders.

**Self-review:** correctness — the deterministic loss/reorder simulation covers
ordered delivery under 33% datagram loss, duplicate suppression, the NAK-storm
regression, and hostile-input rejection; codecs have round-trip + malformed-input
tests. Performance — sans-I/O cores allocate per-datagram only (Box<[u8]> moves,
no copies through the channels); known debt: `socket.send_to().await` in the
listener loop serializes sends (fine at Phase 1 scale, revisit with a dedicated
send task + batching before load testing). Memory — every inbound queue is
bounded (recv window, ordered queue, splits, ACK expansion, outbound byte cap).
API — the io surface is 4 types; vendored interior docs are filled in as modules
get rewritten. Extensibility — cookie handling, IPv6 dual-stack, and per-session
config knobs already have hooks.

## Phase 0 — Skeleton (workspace, config system, CI, logging)

**Delivered:** Cargo workspace (`velors-config`, `velors-telemetry`, `velors-protocol`
seed, `velors` binary), CI (fmt, clippy `-D warnings`, test), GPL-3.0 license +
`CREDITS.md`, and the full layered configuration system.

**References followed:** Pumpkin's `pumpkin-config` for per-section typed structs with
`serde(default)` + validation; PocketMine-MP's `pocketmine.yml`/`server.properties`
and BDS `server.properties` for the knob surface (every meaningful knob has an
equivalent, plus Velors-specific layers). The layering/provenance/migration/preset
machinery has no direct equivalent in the references — designed here, tested heavily.

**Key design decisions:**

- **Schema as single source of truth.** `velors-config/src/schema.rs` holds one
  `KeyMeta` per leaf key (doc line + hot-reload class). The generated default file,
  `--print-config`, unknown-key detection with "did you mean" suggestions, and reload
  classification all derive from it. Tests enforce exact sync with the typed model in
  both directions, plus TOML-header contiguity, so drift fails CI.
- **Provenance-tracked merging.** Layers merge as TOML trees (defaults → preset →
  `velors.toml` → `conf.d/*.toml` → `VELORS__*` env → `--set`); each leaf records its
  last writer. Env vars and CLI sets are individual single-key layers so each keeps
  its own attribution.
- **Preset below user keys.** The effective `preset` is pre-scanned across user layers
  (highest precedence wins), then its overlay is merged *before* any user keys, so
  users can override any preset value and `--print-config` attributes preset-applied
  values to the preset.
- **Migration engine ships before the first migration.** `config-version = 1` is
  current; the chain/backup/rewrite machinery is exercised by tests with synthetic
  steps. Comment preservation on migrated files is deferred to `toml_edit` when the
  first real migration ships (noted in code).
- **Version constants centralized from day one.** `velors-protocol/src/version.rs`
  exists already; `velors-config`'s default `protocol.versions` reads it rather than
  hard-coding a string.
- **Size-based log rotation.** `tracing-appender` only rotates by time; operators
  configure `rotate-max-size-mb`/`rotate-keep`, so `velors-telemetry` implements a
  size-rotating writer behind tracing's non-blocking channel (log I/O never stalls
  the future tick loop).

**Forward-aware hooks for later phases:** `reload::diff` classification is ready for
`/velors reload` (Phase 9–10) and a file watcher; `world_overrides` is ready for
velors-world (Phase 4); `LoadedConfig.merged` + provenance feed the mdBook config
reference generator; `[network.proxy]` exists now so Phase 2's login layer designs
against it; the tokio runtime honors `[performance] async-io-threads` and is where the
Phase 1 listener attaches.

**Acceptance verified:** binary starts, generates the commented default file on first
run, loads layered config (file + drop-in + env + CLI demonstrated), prints banner and
version line; `--print-config` shows merged values each annotated with its source;
`--check-config` exits non-zero on range violations and unknown keys with helpful
messages.

**Self-review:** correctness — 36 tests cover precedence, provenance, presets,
unknown keys/suggestions, shape errors, collected validation, migration
backup/rewrite/future-version refusal, world overrides, reload classification,
generated-file round-trip, rotation; two real bugs found and fixed by tests before
first commit (TOML section re-opened by generator; rotation data-conservation
misassumption). Performance — config work is startup-only; log path is non-blocking;
no allocations in any per-tick path yet. Memory — plain-data config, cheap clones by
design. API consistency — one loader entry point, typed errors per failure mode.
Extensibility — new keys require touching model + schema and nothing else, enforced
by tests. Debt noted: migrated files lose comments until `toml_edit` lands.
