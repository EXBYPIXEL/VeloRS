# velors 0.8.5 (2026-12-25)

## فارسی

### پرفورمنس
- تیک سرور دیگر منتظر پاسخ موتور mob AI نمی‌ماند؛ انتظار تا ۵۰ میلی‌ثانیه‌ای هر تیک حذف شد.
- حرکت بازیکن‌ها یک‌بار در هر تیک و به‌صورت بچ برای هر گیرنده ارسال می‌شود؛ صف خروجی شبکه بازطراحی شد و تأخیر چت زیر بار از چند ثانیه به حدود ۵۰ میلی‌ثانیه رسید.
- انکود چانک ۴۰٪ سریع‌تر و تیک mob با ۲۰۰ ماب ۶۳٪ سریع‌تر شد؛ گرید بلاک mob AI کش و باینری شد.
- در بنچمارک داخلی، سرور با ۱۰۰ بازیکن فعال روی دنیای فلت TPS ۲۰ را نگه داشت.

### جنریشن و موتورها
- کرش جنریشن java روی چانک اسپاون رفع شد؛ روستا، ماین‌شفت و سازه‌ها به‌درستی تولید می‌شوند و هر دو موتور جنریشن و mob AI (bedrock و java) از کانفیگ قابل انتخاب‌اند.
- اسپاون ندر زیر سقف برمی‌گردد و پورتال ندر به‌درستی روشن و لینک می‌شود.
- کریستال اند با یک ضربه منفجر می‌شود، دراگون از کریستال‌ها هیل می‌گیرد و End City با جای‌گذاری وانیلا تولید می‌شود.

### گیم‌پلی
- mob AI: کریپر به بازیکن نزدیک و منفجر می‌شود، پیلیجر و اسکلتون تیر می‌زنند، راوجر و واردن حمله می‌کنند و ویلیجر در روز فعالیت می‌کند.
- تیرکمان با نگه‌داشتن کلیک تیر می‌زند و جهت تیر درست است؛ اینونتوری در باز کردن‌های بعدی هم باز می‌شود.
- ماب‌های hostile در روز آتش می‌گیرند و می‌میرند؛ ناک‌بک طبق وانیلا شد.
- بیکن، ماهیگیری با لوت وانیلا، افکت آب‌وهوا و چند مکانیک کوچک دیگر کامل شدند.
- لیست کامندها کامل شد (۱۱۷ کامند) و اتصال از پشت پروکسی WaterdogPE پشتیبانی می‌شود.

### پلاگین
- کال‌بک پاسخ فرم برای هر چهار SDK (PHP، Python، Go و Rust) اضافه شد.

فایل‌ها: `velors.apk` (versionCode 34)، `velors-windows-x86_64.zip` و `velors-linux-x86_64.zip`.

## English

### Performance
- The server tick no longer blocks waiting on the mob AI engine; the up-to-50 ms per-tick wait is gone.
- Player movement is coalesced and batched once per tick per recipient; the outbound network queue was reworked and chat latency under load dropped from seconds to around 50 ms.
- Chunk encoding is 40% faster and the mob tick with 200 mobs is 63% faster; the mob AI block grid is cached and binary.
- In internal benchmarks the server held 20 TPS with 100 active players on a flat world.

### Generation and engines
- Fixed the java generation crash on spawn chunks; villages, mineshafts and structures generate correctly, and both generation and mob AI engines (bedrock and java) are selectable in the config.
- Nether spawns return below the roof and nether portals light and link correctly.
- End crystals explode on a single hit, the dragon heals from crystals, and End Cities use vanilla placement.

### Gameplay
- Mob AI: creepers approach and detonate, pillagers and skeletons shoot, ravagers and wardens attack, and villagers stay active during the day.
- Bows fire on held click with correct arrow orientation; the inventory opens reliably on repeated use.
- Hostile mobs burn and die in daylight; knockback now matches vanilla.
- Beacons, vanilla fishing loot, weather effects and several smaller mechanics are complete.
- The command list is complete (117 commands) and connecting through a WaterdogPE proxy is supported.

### Plugins
- Form answer callbacks added to all four SDKs (PHP, Python, Go and Rust).

Files: `velors.apk` (versionCode 34), `velors-windows-x86_64.zip`, `velors-linux-x86_64.zip`.

---

# velors 0.8.4 (2026-12-24)

## فارسی

- صدای کندن و شکستن بلاک برگشت و دراپ و پیکاپ آیتم در سوروایوال درست شد.
- ماب‌های hostile در روز آتش می‌گیرند، اسکلتون تیر می‌زند و زامبی از فاصله وانیلا هدف می‌گیرد.
- مولتی‌پلیر: اسم بازیکن همیشه بالای سرش است، بازیکن‌ها دیگر توی زمین دیده نمی‌شوند و اسکین از کلاینت گرفته می‌شود و بعد از مرگ می‌ماند.
- فال دمیج، دمیج و ناک‌بک طبق وانیلا شد.
- کیک شدن کلاینت‌های 1.21.90 و 1.26.52 و تجربه کنسول درست شد.
- Plugin API گسترده‌تر شد: ثبت آسان AI ماب، اسکوربورد، باس‌بار، فرم و JSON UI؛ پلاگین ScoreHud هم در ریپو هست.

فایل‌ها: `velors.apk` (versionCode 33)، `velors-windows-x86_64.zip` و `velors-linux-x86_64.zip`.
محدودیت صادقانه: تست گوشی واقعی برای بعضی فیکس‌ها هنوز لازم است و بیلد ویندوز کراس‌کامپایل است.

## English

- Block dig/break sounds are back; survival drops and pickup fixed.
- Hostile mobs burn in daylight, skeletons shoot, zombies acquire at vanilla range.
- Multiplayer: always-on nametags, players no longer sink into the ground, client skins load and survive death.
- Fall damage, damage and knockback match vanilla.
- 1.21.90 and 1.26.52 client kicks and console experience fixed.
- Wider Plugin API: easy mob-AI registration, scoreboard, boss bar, forms and JSON UI; ScoreHud plugin included in the repo.

Files: `velors.apk` (versionCode 33), `velors-windows-x86_64.zip`, `velors-linux-x86_64.zip`.
Honest limits: some fixes still need a real-phone test; the Windows build is cross-compiled.

# velors 0.8.3 (2026-12-24)

## فارسی

نسخه 0.8.3 پنج دسته فیکس را یکجا می‌آورد:

- ماب و دایمنشن: ماب‌ها در حلقه و فاصله دور دیگر گیر نمی‌کنند
  (در تست مصنوعی ۳۳ از ۳۶ زامبی به بازیکن رسیدند؛ قبلاً ۹ از ۳۶)،
  دراگون اند دیگر وسط هوا فریز نمی‌شود (مسیر پرواز ۲۵۳ بلاک در
  ۴۰ ثانیه؛ قبلاً ۲۶ بلاک و ۳۳ ثانیه فریز) و کریستال‌های اند
  دوبرابر اسپاون نمی‌شوند (۲۰ به ۱۱؛ یک تکراری هنوز ممکن است).
- گیم‌پلی: کریتیو با count درست و انتخاب آیتم جایگزین با اسم
  واقعی، صدای شکستن بلاک برای خود بازیکن، و فیکس‌های
  kill/respawn/movement.
- امنیت و OP: دیفالت امن — بازیکن تازه‌وارد دیگر OP نیست
  (`op-all-players=false`)، فقط اسم‌های داخل `ops.txt` اپراتورند،
  `allow-cheats=false` و `packet-log=false`. اگر سرور خصوصی
  می‌خواهید همه OP باشند، خودتان در `server.properties` فعالش کنید.
- مولتی‌ورژن: هر ۲۳ پروتکل (1.21.0 تا 1.26.60) روی همان پورت
  19132 جوین، چانک، حرکت، اینونتوری و کریتیو دارند؛ بلاک/آیتمی
  که کلاینت نمی‌شناسد با جایگزین ولی با اسم واقعی خودش نشان
  داده می‌شود و هویتش حفظ می‌شود. در تست کلاینت مصنوعی هر ۲۳
  پروتکل پاس شدند، ولی تست گوشی واقعی هر نسخه هنوز لازم است —
  بعضی نسخه‌ها هنوز crafting data، صدا، تایتل یا لیست دستورها
  ندارند (جزئیات در ماتریس داخل ریپو).
- پرفورمنس: انکود و جنریشن چانک single-flight، حذف ری‌انکود
  اضافه، autosave و warmup بهتر (در بنچ داخلی تا ۱۰٫۸ برابر
  روی مسیر داغ؛ عدد بنچ است، نه قول روی هر سرور).

فایل‌ها: `velors.apk` برای اندروید (versionCode 32)،
`velors-windows-x86_64.zip` برای ویندوز و
`velors-linux-x86_64.zip` برای لینوکس. در هر سه نسخه فقط فایل
اصلی و `server.properties` جلوی کاربر است و داده‌های داخلی در
پوشه مخفی `.velors/` قرار می‌گیرند.

محدودیت صادقانه: بیلد ویندوز کراس‌کامپایل شده و روی ویندوز
واقعی اجرا نشده؛ APK تست گوشی واقعی می‌خواهد؛ مولتی‌ورژن با
کلاینت مصنوعی تست شده، نه گوشی هر نسخه.

## English

velors 0.8.3 combines five fix batches:

- Mobs/dimensions: mobs in a ring/at range no longer stall
  (synthetic probe: 33/36 zombies reached the player, was 9/36),
  the ender dragon no longer freezes mid-air (253-block flight
  path in 40s, was 26 blocks + 33s frozen), end crystals no
  longer double-spawn (20 -> 11; one duplicate may remain).
- Gameplay: creative count/substitute pick with real names,
  block-break sound reaches the breaker, kill/respawn/movement
  fixes.
- Security/OP: secure by default — new joiners are members
  (`op-all-players=false`), only `ops.txt` names are operators,
  `allow-cheats=false`, `packet-log=false`. Opt back in via
  `server.properties` for a private server.
- Multi-version: all 23 protocols (1.21.0 to 1.26.60) join on
  port 19132 with chunks, movement, inventory and creative;
  unknown blocks/items show as substitutes carrying their real
  name and identity. All 23 passed a synthetic-client test;
  real-client tests per version are still owed, and some
  versions lack crafting data, sound, titles or command lists
  (see the matrix in the repo).
- Performance: single-flight chunk encode/generation, no
  redundant re-encode, autosave and warmup improvements (up to
  10.8x on the hot path in the internal bench; a bench number,
  not a promise for every server).

Downloads: `velors.apk` for Android (versionCode 32),
`velors-windows-x86_64.zip` for Windows and
`velors-linux-x86_64.zip` for Linux. Each build shows only the
main file and `server.properties`; internal data lives in the
hidden `.velors/` folder.

Honest limits: the Windows build is cross-compiled and has not
been run on real Windows; the APK still needs a real-phone
test; multi-version was tested with a synthetic client, not a
real client of each version.

---
# velors 0.8.2 (2026-12-24)

## فارسی

نسخه 0.8.2 روی رفع لگ تمرکز دارد؛ همان فیکسی که روی سرور زنده
تست شد و سرعت را به‌وضوح بالا برد:

- آپدیت‌های بلاک هر تیک برای هر بازیکن در یک بسته ادغام می‌شوند
  و فقط برای چانک‌هایی ارسال می‌شوند که بازیکن لود کرده است؛
  آپدیت‌های قدیمیِ در صف، جای خود را به نسخه تازه می‌دهند و
  روی هم انباشته نمی‌شوند.
- ارسال چانک‌ها سقف دارد: وقتی صف خروجی پر است، چانک‌ها در صف
  می‌مانند و بی‌جهت علامت «ارسال‌شده» نمی‌خورند.
- چت، زمان بازی، جواب دستورها و حرکت بازیکن از بسته‌های چانک
  جلو می‌زنند؛ یک چانک گیرکرده دیگر کل صف را قفل نمی‌کند.
- پروفایل پنجره انتقال دسکتاپ بهینه شد و رفت‌وبرگشت هوش مصنوعی
  ماب‌ها روی نخ جداگانه با سقف زمانی انجام می‌شود تا تیک سرور
  منتظر نماند.
- سقف اسپاون طبیعی و فاصله دی‌اسپاون ماب‌ها با رفتار وانیلا
  هماهنگ‌تر شد.

فایل‌ها: `velors.apk` برای اندروید (versionCode 31)،
`velors-windows-x86_64.zip` برای ویندوز و
`velors-linux-x86_64.zip` برای لینوکس. در هر سه نسخه فقط فایل
اصلی و `server.properties` جلوی کاربر است و داده‌های داخلی در
پوشه مخفی `.velors/` قرار می‌گیرند.

محدودیت صادقانه: بیلد ویندوز کراس‌کامپایل شده و روی ویندوز
واقعی اجرا نشده است؛ APK هم هنوز تست گوشی واقعی می‌خواهد.
گیم‌پلی کامل امروز بومی 1.21.50 است و ترجمه گیم‌پلی نسخه‌های
دیگر هنوز در حال انجام است.

## English

velors 0.8.2 is the lag-fix release, verified on the live
server before shipping:

- Block updates coalesce per tick into one batch per player,
  only for chunks that player has loaded; stale queued updates
  are superseded instead of piling up.
- Chunk streaming has backpressure: while the outbound queue
  is full, chunks stay queued instead of being marked sent.
- Chat, game time, command replies and movement jump ahead of
  queued chunk batches; one blocked chunk no longer locks the
  whole queue.
- Desktop transport-window profile tuned; mob-AI roundtrips run
  on a worker thread with a bounded wait so the tick never
  stalls on them.
- Natural-spawn caps and mob despawn distances aligned closer
  to vanilla behaviour.

Downloads: `velors.apk` for Android (versionCode 31),
`velors-windows-x86_64.zip` for Windows and
`velors-linux-x86_64.zip` for Linux. Each build shows only the
main file and `server.properties`; internal data lives in the
hidden `.velors/` folder.

Honest limits: the Windows build is cross-compiled and has not
been run on real Windows; the APK still needs a real-phone
test. Full gameplay is native 1.21.50 today; gameplay
translation for the other joinable versions is still in
progress.

---

# velors 0.8.1 (2026-12-23)

Android APK (versionCode 30, new panel), Windows x86_64 and
Linux x86_64 builds from one tree:

- Multi-protocol join on port 19132: clients from 1.21.0 to
  1.26.60 (23 protocols) are dispatched on the same port,
  with translation created only when a player of that
  version joins. Full gameplay is native 1.21.50 today; the
  other 22 versions complete login, StartGame and spawn,
  and their gameplay translation is still in progress.
- Generation and mob AI are each selectable in
  `server.properties` (`bedrock` by default, or `java`). The
  selected engine is live or the server refuses to start;
  there is no silent fallback to another engine.
- Mob AI covers 171/178 goals; the remaining 7 are a known
  limit, not claimed complete.
- Portable desktop layout: data lives beside the executable,
  the full folder layout is created on first boot, registry
  data self-installs, and the vanilla bundle installs in the
  background when it is not needed yet. Console `tps` command
  added; shutdown is bounded.
- Boot-tested from an empty folder on Linux: TPS 20.0/20.
  The Windows build is cross-compiled and was not run on
  Windows; the APK still needs a real-phone test.

The Mojang vanilla bundle is not in this repository; it
downloads at install/first run. Sidecar programs ship as
separate programs with their license files.

---

# velors v0.7.2 (candidate)

EXBY phone-bug wave. Candidate for real-client phone test — not
yet phone-verified, not released, no GitHub push until EXBY
confirms.

Crafting broken packet fixed (stack-id width, response shape,
container ids, recipe preview), skin loads pre-spawn, End portal
activates and dimension change is staggered (no black screen),
primed-TNT entity + lever pose, exact 1713-entry creative
catalog, pose/hurt/death/totem/crit animations + chest lids,
chunk streaming never blocks the tick (TPS), spectator guards,
villager biome/profession skins, skeleton/creeper AI, surface/
village structure fixes, plugin events + actions, Bedrock effect
ids/raid/ominous-bottle rules. Known missing: trial chambers,
creaking heart, byte-exact generation. See CHANGELOG v0.7.2 and
docs/gaps-072/VERSION_REPORT.md.

# velors v0.7.0 (candidate)

Overnight integration build. Candidate for real-client phone test —
not yet phone-verified, not released.

Containers open for real (BlockActorData on chunk/place/open),
block-tick + redstone engines live (fluids, fire, growth, wire
graph, pistons, observers, plates), structures materialise
villagers/POI/loot/spawners once and persist, mob death animation
+ health sync + villager trade UI, full player survival (fall,
shield arc/i-frames, death drops/XP, sleeping), mining enchants
(efficiency/silk/fortune/ore XP). Heavy join packets still
staggered after spawn. Known limits in CHANGELOG v0.7.0.

# velors v0.6.5

Black-screen join fix made permanent (heavy join packets staggered
after spawn, ~3s apart — creative menu/recipes/commands appear a
few seconds after joining), village/jigsaw structure fixes, mob AI
expanded to 81 mobs, and item mechanics wired: absorption hearts,
lingering clouds, item-on-entity (name tag/saddle/lead/armor/dye/
shear/milk/bucket-catch/tame), elytra glide + firework boost,
bundle basics, redstone basics (lever/button -> wire ->
dispenser/dropper/TNT with fuse). Known limits in CHANGELOG.
Candidate for real-client phone test.

# velors v0.6.4

Black-screen join fix, round 2: spawn-area chunks pre-generated in
the background at server start (wait for "[warmup] spawn area ready"
in the log before joining), CraftingData moved after PLAYER_SPAWN.
Abilities/adventure/metadata packets verified byte-identical to the
working 0.5.1. Candidate for real-client phone test.

# velors v0.6.3

Black-screen-on-join fix: chunk generation/delivery was ~10x slower
than 0.5.1, leaving the client on the black loading screen without
movement controls. Generation hot paths cached (density grid heights,
quart climate/biome), streaming budget raised to 12 chunks/tick.
Measured on desktop with the reported seed: first chunk 0.47s (was
3.76s), all 137 chunks in 5.44s. Fresh native library verified in
APK. Candidate for real-client phone test.

# velors v0.6.2

Black-screen-on-join fix: spawn is lifted above the highest solid block of the assembled chunk so the camera cannot start inside terrain. Fresh native library verified in APK. Candidate for real-client phone test; if still black, send the in-app log.

# velors v0.6.1

Items/interaction corrective build on top of v0.6.0: see
CHANGELOG v0.6.1. Candidate for real-client phone test.

# velors v0.6.0 (previous)

Fast, multithreaded Minecraft Bedrock 1.21.50 (protocol 766) server in Rust.
Android APK (arm64 launcher with live log), Windows exe and Linux binary below.
Site: https://velors.ir · License: LGPL-3.0-or-later (changed from MIT)

## Gameplay: items, containers, crafting, PvP
- Spawn eggs (84) and entity-place items (armor stand with snapped yaw,
  boats, minecarts, painting/frames, end crystal) work.
- Block containers: chest/double chest, barrel, ender chest, shulker,
  furnace/blast/smoker with real smelting + ContainerSetData progress
  bars, brewing, hopper, dispenser/dropper, campfire; contents drop on
  break/explosion/setblock; persisted per world.
- Crafting: 1,072 vanilla recipes sent in CraftingData (shaped,
  shapeless, furnace family, stonecutter, smithing); crafting table
  3x3 and inventory 2x2 result previews consume inputs.
- Stations: anvil, grindstone, loom, cartography previews; enchanting
  table options with bookshelf power, lapis and level costs.
- Enchants stored and applied (protection EPF, sharpness family,
  unbreaking, efficiency, knockback, fire aspect ignites players with
  burn ticks/extinguish), armor toughness formula, PvP validation +
  crit/sprint knockback, boat/minecart riding and physics.
- Creative menu in vanilla tab order.
- Player skin loads on join (no pause-menu reload needed).

## Generation + mob AI
- Vanilla noise/density terrain with six-dimensional biome search
  (including depth), feature fix pass (nothing floats / dry
  seagrass removed), jigsaw structures with vanilla spacing/salt,
  stronghold rings, and reworked nether/end generation.
- Seed: empty level-seed = random per new world (persisted), manual
  seed pinned. Measured against a local BDS 1.21.50 world on
  multiple seeds: biome match 95.0–96.8%, height MAE 1.30–3.36
  blocks, underground histogram overlap up to 82.4%. Tuning rounds
  continue after release, validated on held-out seeds.
- 30 mobs with AI: target memory/last-known chase, hazard-aware
  pathfinding, creeper defuse, witch line-of-sight, piglin/hoglin,
  separation, vanilla spawn equipment and rules.

## Honest limits
Candidate for real-client phone test. Item NBT display lost on full
inventory sync; anvil prior-work penalty, real map data, banner
persistence, boat variants, enchant RNG simplified; generation is
vanilla-like, not yet byte-identical Bedrock (BDS diff above).
