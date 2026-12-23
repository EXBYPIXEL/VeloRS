#!/usr/bin/env python3
"""Derive worldgen-bundle/block_flags.json -- and why it needs facts.json.

Research result (code, not guesswork): GeneratorData::load
(crates/horizon-world/src/worldgen/generator/data.rs) reads
block_flags.json as Vec<(bool, bool)> -- [is_air, has_fluid] per
registry state, in registry order -- and hard-errors unless
flags.len() == registry.len(). The registry is the Java-shaped
BlockRegistry built from prepared resources' facts.json
(level/data.rs load_registry_with_flags ->
BlockRegistry::from_facts_json_bytes), whose rows are
[name, air, fluid, description, state, ...]
(registry/facts.rs Row: column 1 = air, column 2 = fluid).

Consequences:
  * block_flags.json is exactly facts.json's (air, fluid) columns, in
    row order. That derivation is lossless and is what --facts does.
  * It CANNOT be derived from the datapack alone: data/minecraft/**
    has no per-state table at all (no block registry, no state list,
    no air/fluid facts). Inventing flags from block names (air-like
    names, waterlogged properties) would fabricate registry facts and
    silently desync from registry.len() ordering. This tool therefore
    refuses a datapack-only derivation instead of guessing.
  * facts.json itself is a prepared-resources export (Horizon
    horizon-prepare's VanillaHeightmapOracle over the pinned 26.3
    server jar; docs/PREPARED_RESOURCES.md). Until that export exists
    locally, GeneratorData::load cannot run -- block_flags is one of
    the data-parked blockers, not a converter bug.
  * Cross-checks available without Java: defaults must name every
    distinct state name exactly once and point at a row of that name
    (registry.rs from_states enforces the same); air rows must be
    air-like names only as a sanity report, never as a correction.

Usage:
  bundle_block_flags.py --facts <prepared>/facts.json
                        [--out .local-bundle/worldgen-bundle/block_flags.json]
                        [--check-only]
  bundle_block_flags.py --explain   # print the derivation contract

Exit 1 (no file written) when facts.json is absent or malformed.
"""
import argparse
import json
import os
import sys

AIR_NAMES = {"minecraft:air", "minecraft:cave_air", "minecraft:void_air"}


def derive(facts):
    """facts.json dict -> ([[air, fluid], ...], report dict)."""
    states = facts.get("states")
    defaults = facts.get("defaults")
    if not isinstance(states, list) or not states:
        raise ValueError("facts.json: missing/empty 'states' array")
    if not isinstance(defaults, dict) or not defaults:
        raise ValueError("facts.json: missing/empty 'defaults' object")
    flags, names = [], []
    for i, row in enumerate(states):
        if not isinstance(row, list) or len(row) < 5:
            raise ValueError(f"facts.json states[{i}]: row shorter than 5 columns")
        name, air, fluid = row[0], row[1], row[2]
        if not isinstance(air, bool) or not isinstance(fluid, bool):
            raise ValueError(f"facts.json states[{i}]: air/fluid not booleans")
        state = row[4]
        state_name = state.get("id") or state.get("Name") or state.get("name") \
            if isinstance(state, dict) else state
        if isinstance(state_name, str) and ":" not in state_name:
            state_name = "minecraft:" + state_name
        names.append(state_name or name)
        flags.append([air, fluid])
    # Mirror registry.rs from_states: one default per distinct name,
    # each pointing at a row of that same name.
    distinct = set(names)
    canon_defaults = {("minecraft:" + k if ":" not in k else k): v
                      for k, v in defaults.items()}
    if set(canon_defaults) != distinct:
        raise ValueError(
            f"facts.json defaults cover {len(canon_defaults)} names, "
            f"states carry {len(distinct)} distinct names")
    for name, idx in canon_defaults.items():
        if not isinstance(idx, int) or not (0 <= idx < len(names)) \
                or names[idx] != name:
            raise ValueError(f"facts.json default {name} -> bad row {idx}")
    report = {
        "states": len(flags),
        "blocks": len(distinct),
        "air_states": sum(1 for a, _ in flags if a),
        "fluid_states": sum(1 for _, f in flags if f),
        "air_names": sorted({n for n, (a, _) in zip(names, flags) if a}),
    }
    unexpected_air = set(report["air_names"]) - AIR_NAMES
    if unexpected_air:
        # Report only: facts are the export's word, never "corrected" here.
        report["unexpected_air_names"] = sorted(unexpected_air)
    return flags, report


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--facts", default=None, help="prepared resources facts.json")
    ap.add_argument("--out",
                    default=".local-bundle/worldgen-bundle/block_flags.json")
    ap.add_argument("--check-only", action="store_true")
    ap.add_argument("--explain", action="store_true",
                    help="print why datapack-only derivation is refused")
    args = ap.parse_args(argv)
    if args.explain or not args.facts:
        print(__doc__)
        if not args.facts and not args.explain:
            print("bundle_block_flags: --facts is required; refusing to "
                  "fabricate flags from the datapack", file=sys.stderr)
            return 1
        return 0
    try:
        with open(args.facts, encoding="utf-8") as fh:
            flags, report = derive(json.load(fh))
    except Exception as exc:
        print(f"bundle_block_flags: {exc}", file=sys.stderr)
        return 1
    print(json.dumps(report, indent=2, sort_keys=True))
    if args.check_only:
        return 0
    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    tmp = args.out + ".part"
    with open(tmp, "w", encoding="utf-8") as fh:
        json.dump(flags, fh)
        fh.write("\n")
    os.replace(tmp, args.out)
    print(f"wrote {args.out}: {len(flags)} [is_air, has_fluid] rows "
          f"(must equal registry.len() at GeneratorData::load)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
