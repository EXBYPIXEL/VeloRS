# World generation: references, seed, QA

velors generation is vanilla-*like*, not byte-for-byte Mojang.
This doc records the reference strategy agreed for the project,
the seed rules, and how generation quality is measured.

## Reference strategy

- **Overworld** — Paper/Java vanilla algorithms and data as the
  reference (5-noise climate: temperature, humidity,
  continentalness, erosion, weirdness; offset/factor/jaggedness
  terrain shaping; biome selection by climate parameter ranges;
  surface rules; placed-feature survival rules), rewritten in
  Rust. Vanilla worldgen data (noise octave tables, biome
  parameters) is consulted as data, code is not copied.
- **Nether / End** — Nukkit / PowerNukkitX staged generation
  (biome map → terrain → features/population) as the algorithmic
  reference, rewritten in Rust with vanilla parameters: nether
  height 0..127, bedrock floor/ceiling, lava sea at y31, five
  biomes; end main island, ~1000-block void ring, outer islands.
- **BDS black-box QA** — the gold standard is diffing against a
  real Bedrock Dedicated Server world with the same seed.
  minecraft.net and its Azure CDN are unreachable from the build
  VM (empty reply / timeout), so BDS cannot be downloaded there
  and third-party repacked binaries are not run. Instead:
  - `tools/bds_diff.py` diffs a BDS chunk dump against a velors
    dump (biome/surface census, height distribution, ocean
    fraction, per-column same-seed agreement). Run BDS anywhere
    it works, dump columns to the documented JSON, diff.
  - `examples/gen_metrics.rs` measures velors itself over wide
    areas and several seeds (biome census, height percentiles,
    ocean/shore/mountain fractions, nether census, end island
    coverage) for comparison against vanilla parameter
    expectations and future BDS dumps.
  - `examples/qa_scan.rs` + `worldgen::audit_features` enforce
    placed-feature survival rules (support, soil, water):
    floating/misplaced features must be 0 across biome regions.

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

## Known approximations

- No 3D density function / aquifer system; terrain is a
  heightfield with cave carving, so overhangs and exact vanilla
  coastlines differ. Same seed ≠ same world as BDS; the goal is
  the same *kind* of world with vanilla proportions.
- Noise seeds/RNG are velors' own (Python-compatible MT19937 for
  feature placement), not Mojang's.
- Structure placement uses real vanilla templates with
  velors' own location RNG; structure *positions* for a seed
  will not match BDS.
