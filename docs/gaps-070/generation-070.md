# velors 0.7.0 — Generation tuning phase 2 (BDS black-box metrics, 2026-12-15)

Measurement only. No main `src/` edited (integrator busy); no push.
Method: BDS 1.21.50 local black-box saved-world harvest
(`~/workspace/velors-genlab/tools/bds-compare/`, tickingarea at origin,
LevelDB parse; no decompilation, BDS never redistributed) vs velors
offline `gen_dump` (real chunk path incl. structures, radius 6 around
origin). Height = highest non-air block per column (trees/snow count),
top = that block, biome = surface biome id, hist = all-block histogram
overlap (intersection/union). Common chunks only.

## Provenance (read before quoting any number)

- velors side: snapshot copy of main taken 2026-12-15 ~05:22 Tehran
  (Cargo version 0.7.0), built in `/tmp/velors-main-snap`, **not** the
  stale genlab copy and not a phone/APK test. Generation files were
  re-hashed at 05:36 Tehran and are byte-identical to main at that
  moment: `worldgen.rs 499d255420f2`, `density.rs 2b50160594e0`,
  `biome_params.rs a33021744798`, `dimensions.rs 040c4fb06103`,
  `vanilla_noise.rs cc42b1c7f028`, `terrain_splines.rs 985b8623ddab`,
  `structures.rs b368ea9a9686`, `features.rs 3047d3d1fc82`,
  `registry.rs df9bbe6480ab6` (sha256 prefixes). Other `src/` files
  changed during the run (integrator); they are not on the gen path.
  If any gen file above changes, these numbers are stale.
- BDS side: fresh harvests 2026-12-15 05:23–05:33 Tehran for every
  seed below (20261214 re-harvested; its Dec-14 file had been
  overwritten with 0 chunks). Chunk counts vary with CPU contention
  (1.5 shared cores, parallel slots): held-out seeds got only 9 and
  15 chunks — small samples, flagged per row.
- Seeds: tuning = 20261214 / 42 / 12345 (used in rounds 0–2);
  held-out = 777001 / -987654321 (never used for tuning before today,
  checked against TUNING_LOG + metrics.jsonl); phone seed =
  -7179544617146600325 (EXBY's 0.6.x phone-test seed, not tuned on).
- Raw outputs: genlab `tools/bds-compare/out/seed-*-bds.json`,
  `seed-*-velors-main070.json`, `phase2-main070-metrics.json`;
  analysis script `tools/bds-compare/phase2_analysis.py`.
- Prior rounds for comparison (genlab copy, Dec 14): round 2 height
  exact 21.5% / MAE 3.36 (seed 42), 0.8% / 1.30 (12345). Those were
  pre-0.6.5-main; do not mix with the table below.

## Overworld results (current main snapshot vs BDS)

| seed | kind | chunks | cols | height exact | MAE | bias (vel−BDS) | within ±1 | top exact | biome exact | hist overlap |
|---|---|---|---|---|---|---|---|---|---|---|
| 20261214 | tuning | 31 | 7,936 | 54.73% | 1.933 | −0.00 | 70.77% | 39.60% | 89.29% | 89.50% |
| 42 | tuning | 77 | 19,712 | 33.61% | 3.435 | −0.93 | 44.47% | 47.47% | 96.37% | 83.04% |
| 12345 | tuning | 54 | 13,824 | 97.94% | 0.218 | −0.13 | 98.42% | 98.50% | 96.77% | 83.16% |
| 777001 | held-out | 9 | 2,304 | 76.43% | 1.294 | +0.30 | 80.25% | 70.01% | 88.45% | 92.22% |
| -987654321 | held-out | 15 | 3,840 | 100.0% | 0.000 | 0.00 | 100% | 99.97% | 96.59% | 64.43% |
| -7179544617146600325 | phone | 31 | 7,936 | 19.46% | 4.513 | +2.04 | 29.75% | 38.28% | 96.40% | 91.19% |

Pooled (column-weighted): tuning 59.09% exact / MAE 2.08 / biome
95.15% / hist 84.32% (41,472 cols); held-out 91.16% / 0.49 — **but
flattered**: -987654321 origin is all deep ocean (height 62 everywhere,
trivially exact; its hist overlap 64.43% is the worst row, i.e.
underground composition diverges where surface cannot show it). The
land held-out seed 777001 (76.43% / MAE 1.29, only 9 chunks) is the
honest held-out signal. All-6 pooled: 56.98% exact, MAE 2.25.

### What the diagnostics say (gaps, in impact order)

1. **Tree/feature placement dominates top-block and much height error
   on land.** Seed 42 dark forest (biome 29): MAE 4.29, bias −1.31;
   top mismatches are oak↔dark-oak leaves and leaves↔grass (trees in
   wrong places / wrong species mix). Phone seed forest/birch: MAE
   4.54/4.37, bias +2.1/+1.7 (velors trees taller/denser or terrain
   higher — height metric includes canopy, so this is not pure
   terrain). Seed 20261214 taiga (30): MAE 3.0 while frozen
   river/beach/snowy plains are MAE 0.17–0.52 — again canopy.
   Terrain-only height (excluding leaves/logs) is not yet measured;
   add it before tuning density further, or density tuning will chase
   tree noise.
2. **Snow/ice surface rules missing/wrong** (20261214): BDS top
   snow_layer vs velors spruce_leaves 1,778 cols, BDS ice vs velors
   water 1,658 cols — frozen river/ocean not freezing, snow layer not
   placed on canopy/ground. This alone caps top-exact at ~40% there.
3. **Underground composition systematically off** (hist 83–92% land,
   64% deep ocean): velors stone/deepslate too high; granite/diorite/
   andesite/tuff blobs ~25–35% too low; clay almost absent (42:
   BDS 33,009 vs velors 236; 12345: 23,184 vs 588); moss_block low
   (20,741 vs 3,381); sandstone low (51,482 vs 4,561, seed 42);
   dripstone low (777001: dripstone_block 2,335 vs 281, pointed
   653 vs 15). Ocean floor: velors gravel far too high, sand/clay
   too low, water volume too high (12345: 358,888 vs 250,888 —
   caves/aquifers under ocean filled differently).
4. **Biome placement is close but edge cases remain** (88–97%):
   20261214 worst (89.29%, snow biome borders); 12345 velors puts
   dark forest (29) where BDS has biome 187 (403 cols, MAE 7.08
   there — that patch is the whole error budget of the seed);
   777001 savanna/river border 88.45%.
5. **Ocean height +1 from round 2 is gone** (12345 ocean MAE 0.01,
   -987654321 exact 100%); do not re-tune sea level.

Not vanilla, not exact: best land seed is 76% height-exact on a
9-chunk sample; mountain/forest seeds are 19–34%. Biome ~95% pooled
is the strongest system; surface features and underground blobs are
the weakest.

## Nether / End (seed 20261214, distributional, same-coord subsets)

Velors side: new offline dim dump built from the same snapshot
(`generate_dimension_chunk`, areas mirroring round.py DIM_AREAS);
per-column summaries via genlab `dim_metrics.summarize_columns`, same
definitions as BDS side. BDS side: fresh dims harvest today
(nether-origin + end-main + end-outer1 areas, 90 s): 43 nether +
10 end chunks, all finalized=2. **End outer-island area yielded 0
saved chunks** (void chunks not persisted), so End = main island only;
outer islands/chorus/end cities are unmeasured. Locate probes today:
fortress (-128,-304), bastion (168,184), end_city (1368,-568) —
structure placement vs velors not yet compared.

**Discard the Dec-14 nether 3-area baseline** (`seed-20261214-bds-dims-
nether-*.json`, kept 50): same coords re-harvested today differ ~3× in
blocks/chunk (e.g. chunk (-4,-2): netherrack 3,260 then vs 22,281
now), consistent with subchunks missing from that .log-only parse.
Its air-frac 78% / lava numbers should not be quoted. Numbers below
use today's harvest only, velors restricted to the same chunk coords.

### Nether origin (28 chunks both sides, name-hist overlap 64.12%)

| metric | BDS | velors |
|---|---|---|
| blocks/chunk | 22,538 | 17,006 |
| biome census | wastes 50.7% / warped 49.1% | wastes 91.5% / warped 8.5% |
| lava /chunk | 2,404 | 10 |
| lava-surface cols | 99.32% | 1.10% |
| blackstone /chunk | 125 | 1,626 |
| warped_nylium /chunk | 219 | 16 |
| magma /chunk | 71.7 | 0.3 |
| quartz_ore /chunk | 115.8 | 22.8 |
| gravel /chunk | 116.4 | 5.0 |
| glowstone /chunk | 6.4 | 40.2 |
| air frac y5–122 | 33.86% | 52.18% |
| band solid % (0–31/32–63/64–95/96–127) | 70/13/65/97 | 100/24/0.2/83 |
| cavern floor mean/p50 | 51.8 / 43 | 39.2 / 39 |
| ceiling underside mean/p50 | 106.3 / 107 | 101.7 / 102 |

Gaps: velors nether is a thin shell — solid below y32 (no lava sea:
lava is only exposed surface, under-lava volume is netherrack/
blackstone), empty band y64–95 (0.2% solid vs BDS 65%), ceiling ~5
lower and thinner. Biome noise puts warped forest at 8.5% where BDS
has 49% at origin (climate uncorrelated-ish at this spot). Blackstone
is 13× too common (basalt-delta material leaking into wastes),
magma/gravel/quartz far too rare, glowstone 6× too common.

### End main island (10 chunks both sides, name-hist overlap 42.98%)

| metric | BDS | velors |
|---|---|---|
| blocks/chunk | 11,386 | 8,302 |
| end_stone /chunk | 8,354 | 2,889 |
| obsidian /chunk | 3,019 | 5,402 |
| biome | the_end 100% | the_end 100% |

Gaps: main island far too thin/small (end_stone 35% of BDS per chunk
on identical coords) and obsidian pillars too thick/tall (1.8×).
Dragon egg/portal not in sampled chunks either side; outer islands,
chorus, gateways, end cities unmeasured (BDS void chunks don't save;
needs setblock-forced harvest or longer preload).

## Next tuning steps (suggested order)

1. Terrain-only height metric (exclude leaves/logs/snow) + re-measure;
   separate density error from feature error before touching density.
2. Surface rules: snow layer + ice freezing; tree species/placement
   RNG per biome (dark forest, taiga, birch).
3. Underground blobs: granite/diorite/andesite/tuff rates, clay disks,
   moss, sandstone, dripstone; ocean-floor gravel→sand/clay.
4. Nether: lava sea volume below y32, solid band y64–95 (density
   ceiling mass), biome climate, blackstone/magma/quartz rates.
5. End: main-island thickness/radius, pillar radius/height; harvest
   outer islands via forced setblock grid.
6. Bigger held-out sample (≥3 land seeds, ≥30 chunks each, run BDS
   slots sequentially to avoid the 9-chunk starvation seen today).
