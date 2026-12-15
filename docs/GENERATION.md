# World generation: references, seed, QA

velors generation is vanilla-*like*, not byte-for-byte Mojang.
This doc records what actually runs in the chunk path, the seed
rules, and how generation quality is measured. Audited
2026-12-15 against stored BDS harvests (see Metrics).

## What runs in the chunk path

Server chunk request (`server::World::chunk`) →
`structures::generate_chunk_with_options` (overworld) or
`dimensions::generate_dimension_chunk_options` (nether/end) →
`worldgen::Gen::generate`:

1. **Climate/biome** — vanilla stack: Xoroshiro128++ +
   MD5 positional splitting, NormalNoise (temperature,
   vegetation, continentalness, erosion, ridge, offset shift),
   sampled at quart origins; biome by quantized 6-D
   parameter-point search incl. depth (`biome_params.rs`,
   points generated from the published climate bands, offsets
   all 0 — vanilla's merged ~7.6k list is not transcribed).
2. **Terrain** — `final_density` (`density.rs`): terrain-shaper
   splines (offset/factor/jaggedness, f32 evaluation),
   `sloped_cheese` + `base_3d_noise` (old blended noise),
   density caves (entrances, cheese, spaghetti 2D/3D, pillars,
   noodle), bottom/top slides, squeeze, 4x8x4 cell
   interpolation. Column height = highest density-solid block;
   chunk fill is a heightfield column fill that carves
   density-air below the surface, so overhangs/cave entrances
   exist but exposed shelf tops get stone, not surface rules.
   Beardifier is 0 (structures stamp after terrain).
3. **Fluids** — no aquifer system. Approximation: water above
   ocean/river floors up to y=62 (`SEA_LEVEL=63` is the datum,
   top water block is 62), density/carver cave air filled with
   lava below y=-54, water under ocean columns, plus hash-cell
   water/lava pockets. Vanilla aquifer cells/barriers and the
   preliminary-surface-level consumer do not exist yet
   (`preliminary_surface_level` is computed in `density.rs`
   but only used for the surface-height scan bound).
4. **Surface** — hand-coded per-biome top/filler/depth profile
   (`surface_profile`), badlands bands, deepslate gradient
   y=0..7, Bedrock bedrock floor (full y<=-63, gradient
   -62..-60, ~3.5/col). Not the vanilla material-rule tree:
   no stone-depth/water-depth conditions, clay-bands stream,
   or per-exposed-face rules.
5. **Underground features** — cave/canyon carvers (own
   ellipsoid-step walk, PyRandom-seeded; vanilla probabilities/
   y-ranges), cave-biome decoration over carver + density
   caves, stone blobs then ores in vanilla order with vanilla
   attempts/y-ranges/targets and per-vein air-exposure discard
   (ellipsoid vein/blob shapes, not vanilla sphere-segment
   blobs; no large copper/iron ore veins), underwater disks,
   amethyst geodes, dungeons.
6. **Decoration** — trees/vegetation with per-biome attempt
   densities and survival validation (`validate_chunk_features`
   + `features::fix_chunk` final pass). RNG is Python-compatible
   MT19937 (`PyRandom`) with invented salts, not vanilla
   decoration seeding, so feature *positions* never match BDS.
7. **Structures** — embedded vanilla templates + procedural
   builders; placement is Java `random_spread` (spacing/
   separation/salt table) with centre biome/height predicate;
   jigsaw assembly (synthetic edge connectors, templates carry
   no jigsaw blocks) for village/ancient city/trail ruins/
   bastion/end city. Missing: trial chambers, buried treasure.
   No beardifier/terrain adaptation beyond foundations.
8. **Nether/End** — own Perlin FBM, not vanilla density/climate:
   nether floor/ceiling heightfields + 3D value-noise carving,
   biome by 2-D FBM nearest point, lava sea y31; end main
   island, ~1000-block void ring, FBM outer islands. Structure
   origins are PyRandom, not vanilla spacing.

## Horizon reference (honest status)

[Horizon](https://github.com/horizon-rust/horizon)
(LGPL-3.0-or-later, Java 26.3) was *studied* for architecture
(density graph/router, aquifer/surface/carver stage order,
parameter-point biome search) — see `HORIZON_RESEARCH.md` in
the genlab workspace. No Horizon code is copied in the
generation modules: `vanilla_noise.rs`/`terrain_splines.rs`
are rewritten from the published vanilla algorithm/datapack
values, `density.rs`/`biome_params.rs` are independent
implementations of the published algorithm (marked in their
headers). velors is LGPL-3.0-or-later, so copying/adapting
Horizon code with attribution is licence-compatible and
approved by the owner, but it has not happened for generation
yet; the Horizon clone was absent (`/tmp/horizon` gone) at the
2026-12-15 audit. Horizon targets Java, so even a copy would
need 1.21.50/Bedrock adaptation (router slots, precision,
biome ids, placement RNG) and BDS verification.

## Metrics (BDS black-box, stored harvests)

`examples/gen_dump <seed> 6 out.json` dumps velors through the
real server chunk path (structures included);
`tools/bds-compare/compare.py <bds.json> <velors.json>` diffs
heights/top-block/biome/histogram on common chunks. BDS
harvests are from 2026-12-14 (BDS 1.21.50.10, LevelDB);
velors dumps 2026-12-15 before/after the audit fixes
(sea-level water top, bedrock gradient, vanilla stone blobs
+ ore discard/variant/targets, cave-biome decoration in
density caves, height clamp removal).

| seed | common chunks | height exact | height MAE | top exact | biome exact | hist overlap |
|---|---|---|---|---|---|---|
| 20261214 | 32 | 37.8% → 53.4% | 2.25 → 2.11 | 44.3% → 44.3%* | n/a† | 79.6% → 91.4% |
| 42 | 60 | 20.8% → 37.1% | 3.43 → 3.35 | 46.5% → 50.0% | 96.3% | 72.1% → 82.0% |
| 12345 | 34 | 0.8% → 96.7% | 1.30 → 0.35 | 97.6% | 94.9% | 73.4% → 82.7% |

\* 20261214 top-exact is frozen-river/ocean ice-vs-water top
mismatch (snow-on-ice at y=63 was tried and reverted: BDS tops
sit at y=62 there, it cost 8 points of height/top exact).
† The stored 20261214 BDS biome ids are a known parser
artifact (ocean/mushroom/swamp); corrected BDS biomes near
origin are snowy taiga/snowy plains/frozen river/snowy beach,
which is what velors produces. Do not quote biome % for it.
Seed 12345 is mostly ocean: 96.7% height-exact there means
density terrain + water level are essentially exact on ocean
columns; land/mountain columns (seed 42) are the remaining
height gap. Generation time was unchanged within noise
(~7 s user time for 169 chunks, release, shared CPU).

## Seed rules

- `level-seed=` (empty, the default): a random seed is rolled
  for a new world, persisted in `worlds/<level-name>/seed.txt`,
  and reused on every later start.
- `level-seed=<number>`: that exact world, every time; the seed
  is also written to `seed.txt`.
- `level-seed=<text>`: hashed with Java `String.hashCode`, like
  vanilla.
- Changing the seed needs a restart and fresh chunks; existing
  edited blocks are keyed to the old world.

## Known approximations (next gaps, impact order)

- Aquifers (cells, barriers, fluid levels) + preliminary
  surface level feeding surface rules.
- Vanilla material-rule surface tree (stone depth, water
  depth, clay bands, exposed-face rules).
- Land height exactness: density stack values are from a
  26.x datapack cross-checked against 1.21 where checked;
  cave trees assumed unchanged — needs a fresh multi-seed
  BDS harvest (held-out seeds, nether/end included).
- Large copper/iron ore veins; vanilla blob/vein shape;
  feature/structure placement RNG (Bedrock's own is closed).
- Trial chambers, buried treasure, beardifier.
- Nether/End vanilla density + climate (currently FBM).
