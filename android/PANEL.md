# Mobile panel (pmpanel-style)

The Android launcher is now a full mobile panel instead of a single
start/stop screen. Design adapted from the owner's own project
**EXBYPIXEL/Android-PacketMinePm-Panel** ("pmpanel", a PocketMine-MP
Android panel, v2.8.0 at commit `891ca58`): near-black background,
translucent glass cards with hairline borders and large radii, blue
primary (`#006fee`), green/red state colors, pill buttons, top bar
with a state pill, floating bottom dock, RTL Persian UI.

That repository has **no LICENSE file** and is a WebView app
(HTML/CSS/JS in `assets/www`). No code, CSS, fonts or assets were
copied from it; the look and layout were reimplemented in native
Android views (`PanelTheme.java`) so the existing no-Gradle build
(`scripts/build-apk.sh`: javac over `android/src/.../*.java`) works
unchanged and no WebView/assets packaging was added. If a license is
later added to pmpanel, keep this attribution either way.

## Tabs

- **داشبورد (dashboard)** — server state pill + card, join address
  (copy), start/stop, online-player count, engine selectors,
  vanilla-bundle status + Import bundle.
- **کنسول (console)** — live log (same native drain, cap and
  formatting as before), copy / share / clear.
- **فایل‌ها (files)** — browse the app data dir (never above it),
  import a file into the current folder, create folders, edit text
  files (incl. `server.properties`) in-app, delete with confirm.
- **پلاگین‌ها (plugins)** — list `plugins/`, import a plugin,
  enable/disable via `.disabled` suffix, delete.
- **بازیکن‌ها (players)** — online players derived from the live log
  plus saved players from `players/*.txt`.

## Engines

Selectors write the native keys in `server.properties`
(`src/config.rs`): `worldgenerator` and `mobai`, each
`bedrock` (= Bedrock) or `java` (= Velors), preserving all other
lines/comments. Both are restart-only natively, so the panel says
so plainly; it never claims a running server switched live, and it
never substitutes the other engine silently.

## Known limits / follow-ups

- Online players are **log-derived** (join/leave phrasing) because
  there is no player-list JNI yet. A `nativePlayers()` JNI returning
  the real session list is the proper fix; until then the UI labels
  the source.
- Plugin enable/disable and file edits apply on next server start
  (native loads plugins/config at startup; `/reload` covers some
  config keys in-game).
- No console command input: there is no command JNI yet. Adding
  `nativeCommand(String)` would let the console tab match pmpanel's
  terminal input row.
