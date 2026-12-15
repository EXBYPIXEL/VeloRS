# velors — LONG MISSION plan (2–3 days+, loop until ~90% vanilla gameplay)

Created 2026-12-15 (worker T, planner only — **no code, no push, no APK in
this task**). EXBY's order, restated as the contract:

> Run nonstop for 2–3 days or more, in a managed parallel loop, until
> velors reaches ~90% vanilla gameplay. Use our own graphical client.
> Take the full checklist + wiki smallest details; implement each item,
> then check/compare it with the client, one by one. The remaining ~10%
> is EXBY's final phone test. Detailed Telegram reports around the clock
> (24h). No GitHub push/release until EXBY confirms the final version.

Companion sources (all in this repo, snapshot 2026-12-15):

- `docs/gaps-072/checklist.md` — 263 inventory items, 16 sections
  (52 IMPLEMENTED / 190 PARTIAL / 21 MISSING on the 0.7.1 tree).
- `docs/gaps-072/WIKI_DETAILS.md` — 123 wiki smallest-detail rows
  W01–W123 (P0 10 / P1 43 / P2 62 / P3 8; PARTIAL 96 / MISSING 16 /
  WRONG 9 / VERIFY 2), incl. the Java-rule-leakage headline.
- Animations catalog `src/animations.rs` — 91 entries
  (10 Wired / 34 Partial / 44 Missing / 3 ClientDriven) + 17-step
  `INTEGRATOR_WIRING`; standalone, **not yet wired into lib.rs/server.rs**.
- Plugin event catalog `src/plugins.rs` — 129 builtin events
  (16 wired today, 113 dispatch-ready but unwired in server.rs).
- Graphical QA client `tools/graphical-client/` + protocol harness
  `tools/gophertest/` (gophertunnel, protocol 766) — decoded world model,
  PNG snapshots (top/section/fpv/hud/skin), `report.json` per run.
  Honest limit (from its README): it proves packets/world state, not
  vanilla rendering, textures, lighting, sound or client prediction.
  EXBY's phone (Xiaomi 12T Pro, real Bedrock 1.21.50) stays ground truth.

---

## 1. The 90% scorecard (measurable, anti-gaming)

### 1.1 Denominator: frozen once, in Wave 0

Raw rows: 263 + 123 + 91 + 129 = **606**. That raw sum double-counts:
wiki rows are mirrored in checklist §17, plugin events overlap checklist
§13, several animation rows overlap wiki W118/checklist items. So Wave 0
builds one **canonical registry** before any % is quoted as official:

- Every row gets one canonical ID: `C001–C263`, `W001–W123`,
  `A001–A091`, `P001–P129`.
- Duplicates become aliases of the primary row (cross-reference kept,
  counted **once**). The deduplicated total is the denominator **D**.
- D, the per-track denominators, and the baseline score are published in
  the first Telegram report of the mission. After that, **D is locked**.
  New items discovered mid-mission go to a `NEW` list; they enter D only
  with EXBY's explicit approval, and the report that adds them restates
  the % before/after. Nobody can reach 90% by shrinking the list.
- **Out-of-scope list (frozen, disclosed, excluded from D):** byte-for-byte
  Mojang generation, vanilla LevelDB world import/export, Education/NPC,
  macOS/iOS builds, plugin WASM transport. These stay named in every
  final report as *not claimed*. If EXBY wants any of them inside the
  90%, that is a denominator change under the rule above — never silent.
  (Android plugin transport is *in* scope as a checklist row; it is not
  waved away.)

### 1.2 Item states and points (the % formula)

Each canonical item is in exactly one state. Points are capped so the
last 10% genuinely belongs to EXBY's phone:

| State | Meaning | Points | Evidence required to enter |
|---|---|---:|---|
| S0 | MISSING or WRONG | 0.00 | — (default) |
| S1 | Logic/table exists, unwired or approximated | 0.25 | Code path exists; grep/read evidence recorded |
| S2 | Wired into the real game path, unproven | 0.50 | Wired call site + unit tests green |
| S3 | Client-verified | 0.90 | A named gophertest/graphical-client scenario asserts it (smallest scenario that can prove it, §4) **and** values checked against wiki/BDS where a number exists |
| S4 | Phone-verified | 1.00 | EXBY passes it on the real client; version + seed/coords recorded |

```
Internal score %  = 100 × (sum of item points) / D        (max reachable pre-phone ≈ 90)
Track score %     = same formula inside each of the 4 tracks
Overall vanilla % = Internal score + phone-verified uplift (S3→S4 = +0.10/item)
```

- **Mission target: Internal score ≥ 90.0%** — i.e. essentially every
  in-scope item client-verified at S3, with the S3→S4 phone uplift being
  EXBY's remaining ~10%. A score above 90 pre-phone is impossible by
  construction; anyone quoting >90 before the phone test is misreporting.
- **Per-track floors (no hiding a weak track inside the average):**
  checklist ≥ 88, wiki ≥ 88, animations ≥ 85, plugin ≥ 85, **and** total
  ≥ 90. All five numbers appear in every report.
- **P0 gate (separate from %):** 100% of P0 rows (wiki P0 10 + checklist
  P0 phone gates: trapdoor/door both ways, chest/container open, chunk
  streaming under load, mob/village aliveness, trees/fall-damage/death
  animation, black-screen stagger guard) must be at S3 or explicitly
  deferred by EXBY in writing. 90% with an open P0 is **not** done.
- **Promotion rule:** the agent who implemented an item cannot promote it
  to S3; a different agent (or the QA lane) runs the scenario and records
  scenario name + run artifact (`report.json` path / snapshot label).
- **Demotion rule:** if a later regression run fails an item's scenario,
  it drops back to S2 (or S0 if broken) in the same report. Scores can
  go down; hiding a regression to protect the % is a mission violation.
- Partial credit is only the ladder above — no invented fractions, no
  "90% of this item". An item is at a state or it is not.

### 1.3 Baseline (planning estimate — Wave 0 replaces it with the recount)

Applying the ladder to today's published counts (pre-dedupe, so treat as
an estimate with provenance, not the official baseline):

| Track | Rows | Points today (est.) | Est. % |
|---|---:|---:|---:|
| Checklist | 263 | 52×0.50 + 190×0.25 + 21×0 = 73.5 | ~27.9 |
| Wiki details | 123 | 96×0.25 + 27×0 = 24.0 | ~19.5 |
| Animations | 91 | 10×0.50 + 34×0.25 + 3×0.50 + 44×0 = 15.0 | ~16.5 |
| Plugin events | 129 | 16×0.50 + 113×0.25 = 36.25 | ~28.1 |
| **Raw total** | **606** | **148.75** | **~24.5** |

Reading: the bulk of the mission is not writing new logic from zero —
190 checklist rows + 113 plugin events + 34 animation rows already have
logic/tables at S1. The work is **wiring + proving** (S1→S2→S3), plus
the genuinely missing systems (trial chambers/vault/ominous trial,
creaking heart/pale-garden loop, block light, map rendering, recipe
unlock, aquifers/surface rules as far as in scope).

---

## 2. Waves (loop, not a waterfall)

Indicative timing for a 72h envelope; waves overlap at the edges, and
the loop (§2.9) repeats until the stop criteria (§6) are met. Time
passing never ends the mission — only the scorecard + bug saturation do.
Checkpoint reports at 24h / 48h / 72h state go/no-go honestly; if <90%
at 72h, the loop continues and the report says so with the remaining
item IDs, not a new promise date.

### Wave 0 — Freeze & baseline (first ~2–4h)
- Build canonical registry + dedupe + out-of-scope list; publish D,
  baseline %, per-track % (Telegram report #1).
- Re-grep evidence lines (concurrent 0.7.2 edits made some rows stale,
  e.g. buried treasure) so S1/S2 assignments are true today.
- Integrator backlog ordered: animations 17 wiring steps, plugin hook
  order (move/interact first), checklist "unwired-logic" list.
- Exit: D locked, every item has owner lane + smallest proving scenario.

### Wave 1 — P0 + Java-leakage purge
- Wiki P0: effect IDs (bad_omen 28 … infested 36), ominous bottle →
  raid/trial omen, raid Bedrock rules (waves 3/5/7, no bonus wave),
  dimension-change stagger retest, pose metadata flags (W118).
- Audit every Horizon/Paper-shaped table for Bedrock divergence
  (cauldron 6 levels/bottle ±2, iron-golem summon rules, nether-portal
  search 128/128, no saturation fast-regen, …). Bedrock 1.21.50 wins.
- Checklist P0 phone gates re-proven by client scenarios (S3) so EXBY's
  retest is confirmation, not discovery.
- Exit: P0 gate green at S3; leakage audit list closed or itemised.

### Wave 2 — Core gameplay loop
- Survival/vitals/physics numbers, containers/crafting/stations
  (incl. single-batch open sequence), items/tools/food/potions/enchants
  wiring (anvil/grindstone/smithing tables), redstone Bedrock order.
- Exit: scripted survival scenario (§4, L5) passes spawn→iron→enchant.

### Wave 3 — Mobs, villagers, structures
- Mob AI per family vs wiki numbers (skeleton aim, creeper swell/env
  damage, …), villager POI/trade/restock/raid, village foundation,
  all structure builders + loot exactness, **trial chambers + trial
  spawner + vault/ominous + breeze/mace chain**, pale garden/creaking
  heart/resin/eyeblossom loop.
- Exit: village-alive + trial-chamber scenarios pass; structure tour
  scenario (locate→enter→loot→relog) green for every structure type.

### Wave 4 — Generation & dimensions
- Biome/terrain metrics vs stored BDS harvest (multi-seed), trees,
  ores/veins, caves, surface profiles; nether/end generation quality,
  portals both ways, dragon fight, respawn anchor/bed rules.
- Exit: BDS-compare metrics at or better than 0.7.1 audit on every seed
  in the matrix; dimension round-trip scenario green 3× in a row.

### Wave 5 — Plugin API completion + commands/gamerules
- Wire the 113 events in catalog order (hot paths gated by
  `has_listeners`), queued-action appliers, snapshot feeds; Bedrock
  commands/gamerules gaps (tickingarea, replaceitem, structure,
  camerashake, recipesunlock, …); recipe-unlock sync; map rendering.
- Exit: plugin track ≥85 with a real example plugin exercising
  move/interact/inventory/entity/block/world events end-to-end.

### Wave 6 — Animations / sounds / particles (all 91)
- Pose flags first, then eat/drink completion (CompletedUsingItem
  0x8E), bow/crossbow/shield, container lids, TNT actor, sleep/swim/
  glide, bell/piston/note/jukebox, fishing, mob one-shots, LevelSound
  0x7B; no-double-play rule.
- Exit: animations track ≥85; every A-row asserted on the wire by a
  named scenario (metadata/event/sound IDs), snapshots attached.

### Wave 7 — Multiplayer, performance, persistence
- 2–4 client scenarios (skins, PvP/knockback, sleep %, shared
  containers, spectator rules), TPS/MSPT budgets under chunk-streaming
  + 200-mob + redstone-clock load, restart/relog persistence matrix.
- Exit: soak (§4 L7) with zero decode errors/crashes; TPS target stated
  with host provenance (VM numbers ≠ phone numbers — say which).

### Wave 8 — Bug-hunt loop (repeats until §6)
- Adversarial passes by agents who did **not** build the system:
  checklist re-audit row by row, wiki re-read per system, fuzz/malformed
  packet probes, boundary values (0/max/overflow), relog/restart at
  every state, two-client race probes.
- Every bug found becomes a registry row (NEW list) with severity;
  P0/P1 bugs block the stop criteria until fixed + scenario-proven.
- Exit: §6 saturation criteria — not "we ran out of time".

### Wave 9 — Candidate & handover (only after §6)
- Fresh builds (APK/Linux/Windows), `verify-dist.sh --require all`,
  artifact hashes/sizes, version bump, final report with per-track %,
  open P3 list, out-of-scope list, and EXBY's phone-test script
  (ordered, seed/coords, pass/fail boxes) for the remaining ~10%.
- **APK goes to EXBY via Telegram for the final test. No GitHub
  push/release until EXBY confirms on his phone.** If his test fails
  items, they demote, the loop reopens at Wave 8 for those systems.

---

## 3. Agent lanes & file boundaries (managed parallel)

One writer per file per wave. `server.rs` is the known bottleneck and
the historical source of "logic exists but unwired" — so wiring is a
dedicated role, not something every lane does to the same file.

| Lane | Owns (only these) | Never touches |
|---|---|---|
| Integrator (1 agent) | `src/server.rs`, `src/lib.rs`, `Cargo.toml` version, dist/verify | lane internals |
| Protocol | `src/packets.rs`, `src/codec.rs`, `src/raknet.rs` | server.rs |
| Generation | `src/worldgen.rs`, `density.rs`, `biome_params.rs`, `vanilla_noise.rs`, `terrain_splines.rs`, `features.rs` | structures.rs |
| Structures | `src/structures.rs`, `src/jigsaw.rs`, `src/dimensions.rs` | worldgen.rs |
| Entities/AI | `src/entities.rs` | player.rs |
| Gameplay | `src/gameplay.rs`, `src/player.rs`, `src/block_tick.rs`, `src/redstone.rs` | entities.rs |
| Items/containers | `src/items.rs`, `inventory.rs`, `containers.rs`, `crafting.rs`, `registry.rs` | server.rs |
| Commands/config | `src/commands.rs`, `config.rs`, `persistence.rs`, `perf.rs` | server.rs |
| Plugins | `src/plugins.rs`, `docs/PLUGINS.md` | server.rs |
| Animations | `src/animations.rs` | packets.rs (requests via integrator) |
| Client QA | `tools/gophertest/`, `tools/graphical-client/` | all of `src/` |
| Scorecard/docs | `docs/gaps-072/*`, registry, reports | code |

Rules:
1. Lane agents deliver logic + unit tests + an exact `INTEGRATOR WIRING`
   note (call sites, cancelled/mutable semantics, packet order) in
   `PARALLEL_NOTES.md` under their own `072-<lane>` section — append-only,
   never edit another lane's section.
2. Integrator merges wiring in small batches; each batch must pass
   `cargo test --release --lib` + the affected client scenarios before
   the next batch. A red batch is reverted/fixed before new wiring.
3. QA lane owns S3 promotion evidence; implementers never self-promote.
4. Black-screen rule is law in every batch: heavy join packets
   (AvailableCommands, CreativeContent, PlayerList, CraftingData) stay
   staggered ~3s apart after PLAYER_SPAWN; same stagger on dimension
   change. Any batch breaking the join scenario is rejected outright.
5. Reference rule: Horizon (LGPL) adapted with attribution, harmonised
   to Bedrock — never claimed as verbatim transplant; Pumpkin/PaperMC
   (GPL) behaviour/values reference only. Java values never override
   Bedrock 1.21.50 wiki/BDS values.
6. No lane pushes, releases, or sends an APK. Only Wave 9 does, and
   only to EXBY via Telegram.

---

## 4. Client scenario matrix (smallest → largest)

Every registry item names the **smallest** level that can prove it; S3
requires that level green, plus the item must not break the next level
up in the wave regression. Levels run cheapest-first so failures are
localised in minutes, not after a full playthrough.

| Level | Scenario | Proves | Cadence |
|---|---|---|---|
| L0 | Unit tests (`cargo test --release --lib`, `go test ./...`) | Tables, math, packet byte shapes | Every batch |
| L1 | Single-packet probe (gophertest steps: `interact:`, `break:`, `authinput:`, `/command`) | One packet/event/metadata flag on the wire, strict decode, 0 unknown packets | Per item |
| L2 | Single-mechanic scenario (chest open −1, craft transaction, fall damage = 7 @10 blocks, lever→wire→lamp, creeper swell metadata, skeleton bow) | One system end-to-end | Per item / per wave |
| L3 | Graphical snapshot check (top/section/fpv/hud/skin PNG + `report.json`) | World state *as decoded*: village shape, structure interior, skin relay, container grid, dimension chunks | Per system, snapshots attached to report |
| L4 | Multi-system scenario (`-scenario full`, `-scenario graphical`) | Join→chunks→craft→container→mob→dimension→TNT→death/respawn in one session, heavy-packet order/timing | Every integrator batch |
| L5 | Scripted survival playthrough (spawn→tools→food→shelter→mine→enchant→nether→stronghold→end→dragon, fixed seed) | The actual gameplay loop a player lives | End of Waves 2–4, then daily |
| L6 | Multiplayer (2–4 gophertest clients: skins, chat, PvP, sleep %, shared chest, spectator-cannot-damage) | Cross-client visibility, poses/animations for seers | Waves 6–7, then daily |
| L7 | Stress/soak (fly/teleport chunk streaming, 200 mobs, redstone clock, TNT chain, join-under-load; ≥1h, TPS/MSPT + decode-error count) | Perf budgets, no stall/holes/crash/desync | Wave 7 + nightly |
| L8 | Persistence (relog + full server restart at saved states: edits, containers, entities, ender chest, villager POI, trial-spawner cooldown) | No loss/duplication | Waves 3/5/7 + pre-candidate |
| L9 | BDS A/B compare (same seed/coords vs stored BDS 1.21.50 harvest: biome %, height MAE, structure positions; wiki value tables) | Vanilla-exactness of numbers, not just presence | Wave 4 + pre-candidate |
| L10 | EXBY phone test (real client, ordered script from Wave 9) | The final ~10%: feel, rendering, touch, phone perf | Once per candidate |

Failure handling: a red level stops promotion for its items, the bug is
filed with the run artifact, and the fix must re-run the same level
green **plus** L4 before the item returns to S3.

---

## 5. Telegram reporting (24h, detailed, Persian)

Cadence — silence is a bug:
- **Wave start / wave end** report, every wave.
- **Heartbeat at least every 2 hours** around the clock, even if the
  honest content is "still on X, blocked by Y" — with current %.
- **Immediate** report for: P0 bug found, P0 fixed+proven, score
  demotion/regression, blocker needing EXBY (approval, decision),
  candidate ready.
- **Daily summary** (Tehran evening): % movement that day, items closed
  by ID, bugs found vs fixed, remaining P0/P1 list, next 24h plan.

Every report carries, in Persian, in this order:
1. درصد فعلی + تغییر نسبت به گزارش قبلی (با صورت/مخرج: امتیاز از D)
2. درصد هر چهار مسیر جدا (چک‌لیست/ویکی/انیمیشن/پلاگین) + وضعیت گیت P0
3. آیتم‌های بسته‌شده در این بازه با ID (مثلاً W40, A012, P031) — نه فقط تعداد
4. باگ‌های پیدا‌شده/رفع‌شده با شدت (P0–P3)؛ رگرسیون‌ها صریح، بدون پنهان‌کاری
5. تست‌ها: تعداد unit، سناریوهای کلاینت اجراشده و نتیجه (سبز/قرمز)،
   اسکرین‌شات گرافیکی وقتی سیستم بصری است
6. الان دقیقاً چه فایل‌هایی/چه سیستمی در دست کدام ایجنت است
7. بلاکرها و تصمیم‌هایی که از EXBY لازم است (اگر هست)
8. قدم بعدی + برآورد بازه‌ای (نه قول قطعی) تا موج بعدی/۹۰٪

Numbers always carry provenance (measured where, against what, before/
after which change). "تمام شد/ونیلا شد" is banned language until §6 +
EXBY's phone pass; the honest words are «کاندید», «کلاینت‌تأییدشده (S3)»,
«منتظر تست گوشی».

---

## 6. Stop criteria — "no bug findable" (all must hold)

The loop stops and Wave 9 begins only when **every** line is true:

1. Internal score ≥ 90.0% with per-track floors (§1.2) met, D unchanged
   since Wave 0 (or changes EXBY-approved and restated).
2. P0 gate 100% at S3 (or EXBY-written deferral per item).
3. Zero open P0/P1 bugs. Open P2/P3 bugs are listed by ID in the final
   report — counted, not hidden.
4. Three consecutive full-matrix runs (L0–L9) green, on three separate
   occasions, with zero new P0/P1 found in the last two Wave-8
   adversarial passes by agents who didn't build those systems.
5. Soak L7 ≥ 1h: zero decode errors, zero crashes, TPS/MSPT inside the
   stated budget (host named).
6. Fresh-agent re-audit: an agent with no prior involvement re-checks a
   random 10% sample of S3 items against their scenario artifacts; any
   false S3 resets criterion 4.
7. Candidate artifacts verified (`verify-dist.sh --require all`, fresh
   native lib in APK — the 0.6.0 stale-lib lesson) before EXBY sees it.

If any criterion fails, the mission continues looping (Wave 8) and the
heartbeat reports which criterion is blocking. There is no "close
enough at 72h" exit; there is only §6 or an explicit EXBY order to stop.

---

## 7. Ready-to-send Persian Telegram plan report

> 🚀 پلن مأموریت طولانی velors آماده‌ست (۲ تا ۳ روز و بیشتر، بدون توقف)
>
> 🎯 هدف: رسیدن به حدود ۹۰٪ گیم‌پلی ونیلا با کلاینت گرافیکی خودمون؛
> ۱۰٪ آخر تست نهایی گوشی توئه. تا تأیید نهایی تو هیچ پوش/ریلیزی روی
> گیت‌هاب نمی‌ره.
>
> 📊 اسکورکارت قابل‌اندازه‌گیری (نه حدسی):
> • مبنا: چک‌لیست ۲۶۳ + ویکی ۱۲۳ + انیمیشن ۹۱ + پلاگین ۱۲۹ = ۶۰۶ ردیف خام
> • موج صفر: تکراری‌ها حذف و مخرج (D) قفل می‌شه؛ بعدش هیچ‌کس نمی‌تونه
>   با کوچیک‌کردن لیست درصد رو بالا ببره
> • هر آیتم: گمشده ۰ ← منطق هست ولی وصل نیست ۰٫۲۵ ← وصل شده ۰٫۵ ←
>   با سناریوی کلاینت ثابت شده ۰٫۹ ← تست گوشی تو ۱٫۰
> • یعنی قبل از تست گوشی سقف درصد ۹۰ئه؛ اون ۱۰٪ دقیقاً مال توئه
> • کف هر مسیر جدا: چک‌لیست و ویکی ≥۸۸، انیمیشن و پلاگین ≥۸۵،
>   و گیت P0 باید ۱۰۰٪ سبز باشه — ۹۰٪ با P0 باز یعنی تموم نشده
> • برآورد امروز (قبل از بازشماری موج صفر): حدود ۲۴٫۵٪؛ بیشتر کار
>   «وصل‌کردن و ثابت‌کردن» منطق‌های موجوده، نه نوشتن از صفر
>
> 🌊 موج‌ها: ۰ قفل‌کردن مبنا ← ۱ رفع P0 و نشت قوانین جاوا (آیدی افکت‌ها،
> رید، دیگ و…) ← ۲ حلقه اصلی سروایوال/کانتینر/ردستون ← ۳ ماب/ویلیجر/
> استراکچر + ترایال چمبر و پیل‌گاردن ← ۴ جنریشن و دایمنشن‌ها ←
> ۵ تکمیل ۱۱۳ ایونت پلاگین و کامندها ← ۶ هر ۹۱ انیمیشن/صدا/پارتیکل ←
> ۷ مولتی‌پلیر و پرفورمنس و سوک ← ۸ حلقه شکار باگ (تکرار تا وقتی باگ
> پیدا نشه) ← ۹ بیلد کاندید و تحویل به تو
>
> 🧪 تست از کوچیک به بزرگ: یونیت ← تک‌پکت ← تک‌مکانیک ← اسکرین‌شات
> کلاینت گرافیکی ← سناریوی کامل ← پلی‌تروی سروایوال تا دراگون ←
> مولتی‌پلیر ۲ تا ۴ کلاینت ← استرس/سوک ← ری‌استارت و ماندگاری ←
> مقایسه با BDS ← و آخرش تست گوشی تو. هر آیتم با کوچیک‌ترین سناریویی
> که ثابت‌ش می‌کنه چک می‌شه و ایجنتی که ساخته‌ش خودش تأییدش نمی‌کنه.
>
> 👥 موازیِ مدیریت‌شده: هر ایجنت فقط فایل‌های خودش؛ فقط اینتگریتور
> server.rs رو دست می‌زنه تا دوباره «منطق هست ولی وصل نیست» پیش نیاد.
>
> 📩 گزارش تلگرام ۲۴ساعته: شروع/پایان هر موج + حداکثر هر ۲ ساعت
> ضربان + گزارش فوری برای باگ P0 یا رگرسیون + جمع‌بندی روزانه.
> هر گزارش: درصد با صورت/مخرج، درصد هر چهار مسیر، ID آیتم‌های
> بسته‌شده، باگ‌های پیدا/رفع‌شده، نتیجه تست‌ها، بلاکر و قدم بعدی.
>
> 🛑 شرط توقف فقط این‌هاست: ≥۹۰٪ با کف‌های هر مسیر + گیت P0 سبز +
> صفر باگ باز P0/P1 + سه اجرای کامل سبز ماتریس تست + دو دور شکار
> باگ توسط ایجنت‌های تازه بدون پیدا شدن باگ جدید + سوک یک‌ساعته
> بدون کرش/خطای دیکد. با تموم‌شدن زمان کار تموم نمی‌شه؛ یا این
> شرط‌ها، یا دستور خودت.
>
> 📄 سند کامل: docs/gaps-072/LONG_MISSION.md
> الان فقط پلن نوشته شده؛ کد/پوش/APK دست نخورده. منتظر «شروع کن» توام.
