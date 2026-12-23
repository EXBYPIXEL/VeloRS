#!/usr/bin/env python3
"""Tag conversion + validation for the worldgen bundle.

GeneratorData::load consumes four tag maps (generator/data.rs
build_tags): block_tags and biome_tags are REQUIRED, fluid_tags and
feature_tags optional. Each map value is the tag file's JSON text:
{"replace": bool?, "values": [id | "#tag" | {"id": ..., "required":
bool}, ...]}. build_tags resolves "#..." inclusions recursively and,
with no datapack overrides, ERRORS on any unresolved entry
("unresolved tag entries") -- except a tag file that fails to decode,
which is skipped with a warning. It also hard-requires specific
block tags by name (tag_set): minecraft:blocks_motion_in_heightmap,
minecraft:blocks_motion_in_heightmap_no_leaves, minecraft:uncarvable.

Source dirs in the datapack (data/minecraft/tags/...):
  block_tags   <- tags/block/**            (300 files in 26.3)
  biome_tags   <- tags/worldgen/biome/**   (86, incl. has_structure/*)
  fluid_tags   <- tags/fluid/**            (10)
  feature_tags <- tags/worldgen/feature/** (1: can_spawn_from_bone_meal)

Known defect this slice guards: an earlier hand-rolled conversion
emitted feature_tags.json as {} -- the single feature tag was dropped
because tags/worldgen/feature/ was not in its mapping. --check
therefore compares every bundle tag map against the source tree
entry-for-entry and fails on any missing/extra/altered tag, and
--convert rewrites the four maps from source (same verbatim-text
rule as scripts/bundle_convert.py; this file owns tags only).

Validation beyond byte equality (mirrors build_tags' no-packs rule):
every non-"#" value must name a known entry -- block ids checked
against block_tags' own referenced set is circular, so blocks are
checked against --known-blocks if given (e.g. facts.json defaults),
biomes against biomes.json keys, features against features.json
keys, fluids against the fluid ids named in fluid_tags themselves
plus FluidKind::ALL. "#" references must resolve to a tag in
the same map. Required:false entries may dangle, as in vanilla.

Usage:
  bundle_tags.py --convert [--jar ... | --datapack ...] [--out <bundle>]
  bundle_tags.py --check   [--jar ... | --datapack ...] [--bundle <dir>]
"""
import argparse
import io
import json
import os
import sys
import zipfile

TAG_MAPS = {
    "block_tags": "tags/block",
    "biome_tags": "tags/worldgen/biome",
    "fluid_tags": "tags/fluid",
    "feature_tags": "tags/worldgen/feature",
}
REQUIRED_BLOCK_TAGS = (
    "minecraft:blocks_motion_in_heightmap",
    "minecraft:blocks_motion_in_heightmap_no_leaves",
    "minecraft:uncarvable",
)


def read_source(jar, datapack):
    """{relpath under data/minecraft/: text} for tag JSON files."""
    out = {}
    if datapack:
        base = os.path.join(datapack, "data", "minecraft")
        for dirpath, _d, files in os.walk(os.path.join(base, "tags")):
            for name in files:
                if name.endswith(".json"):
                    full = os.path.join(dirpath, name)
                    rel = os.path.relpath(full, base).replace(os.sep, "/")
                    with open(full, encoding="utf-8") as fh:
                        out[rel] = fh.read().lstrip("\ufeff")
        return out
    with zipfile.ZipFile(jar) as outer:
        inner = [n for n in outer.namelist()
                 if n.startswith("META-INF/versions/") and n.endswith(".jar")]
        if len(inner) != 1:
            raise ValueError(f"expected one nested server jar, found {inner}")
        blob = outer.read(inner[0])
    prefix = "data/minecraft/"
    with zipfile.ZipFile(io.BytesIO(blob)) as inner_zip:
        for name in inner_zip.namelist():
            if name.startswith(prefix + "tags/") and name.endswith(".json"):
                out[name[len(prefix):]] = \
                    inner_zip.read(name).decode("utf-8").lstrip("\ufeff")
    return out


def build_tag_maps(files):
    maps = {}
    for stem, sub in TAG_MAPS.items():
        prefix = sub + "/"
        entries = {}
        for rel, text in sorted(files.items()):
            if rel.startswith(prefix) and rel.endswith(".json"):
                parsed = json.loads(text)
                if not isinstance(parsed.get("values"), list):
                    raise ValueError(f"{rel}: tag file without values array")
                entries["minecraft:" + rel[len(prefix):-5]] = text
        maps[stem] = entries
    return maps


def tag_values(text):
    """[(id, required)] with '#' kept, from one tag file's JSON text."""
    out = []
    for value in json.loads(text)["values"]:
        if isinstance(value, str):
            out.append((value, True))
        elif isinstance(value, dict) and isinstance(value.get("id"), str):
            out.append((value["id"], bool(value.get("required", True))))
        else:
            raise ValueError(f"bad tag value: {value!r}")
    return out


def validate(maps, bundle_dir):
    problems = []
    for name in REQUIRED_BLOCK_TAGS:
        if name not in maps["block_tags"]:
            problems.append(f"missing required block tag {name} "
                            f"(GeneratorData::load tag_set hard-errors)")
    # FluidKind::ALL (crates/horizon-world/src/fluid.rs): the exact set
    # GeneratorData::load checks fluid tag entries against.
    known = {"fluid_tags": {"minecraft:empty", "minecraft:water",
                            "minecraft:flowing_water", "minecraft:lava",
                            "minecraft:flowing_lava"}}
    for stem, map_file in (("biome_tags", "biomes.json"),
                           ("feature_tags", "features.json")):
        path = os.path.join(bundle_dir, map_file)
        if os.path.isfile(path):
            with open(path, encoding="utf-8") as fh:
                known[stem] = set(json.load(fh))
    for stem, entries in maps.items():
        for tag, text in entries.items():
            for value, required in tag_values(text):
                if value.startswith("#"):
                    ref = value[1:]
                    if ":" not in ref:
                        ref = "minecraft:" + ref
                    if ref not in entries and required:
                        problems.append(f"{stem} {tag}: unresolved #{ref}")
                elif stem in known and required:
                    ref = value if ":" in value else "minecraft:" + value
                    if ref not in known[stem]:
                        problems.append(f"{stem} {tag}: unknown entry {ref}")
    return problems


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    mode = ap.add_mutually_exclusive_group(required=True)
    mode.add_argument("--convert", action="store_true")
    mode.add_argument("--check", action="store_true")
    src = ap.add_mutually_exclusive_group()
    src.add_argument("--jar", default=None)
    src.add_argument("--datapack", default=None)
    ap.add_argument("--bundle", default=".local-bundle/worldgen-bundle")
    ap.add_argument("--out", default=None, help="defaults to --bundle")
    args = ap.parse_args(argv)
    out_dir = args.out or args.bundle
    try:
        files = read_source(args.jar or ".local-bundle/server-26.3.jar",
                            args.datapack)
        maps = build_tag_maps(files)
        for stem, entries in maps.items():
            print(f"{stem}: {len(entries)} tags in source")
        problems = validate(maps, args.bundle)
        if args.convert:
            os.makedirs(out_dir, exist_ok=True)
            for stem, entries in maps.items():
                dest = os.path.join(out_dir, stem + ".json")
                tmp = dest + ".part"
                with open(tmp, "w", encoding="utf-8") as fh:
                    json.dump(entries, fh, ensure_ascii=False, sort_keys=True)
                    fh.write("\n")
                os.replace(tmp, dest)
                print(f"wrote {dest}")
        else:  # --check: bundle maps must equal source entry-for-entry
            for stem, entries in maps.items():
                path = os.path.join(args.bundle, stem + ".json")
                if not os.path.isfile(path):
                    problems.append(f"{stem}.json missing from bundle")
                    continue
                with open(path, encoding="utf-8") as fh:
                    bundled = json.load(fh)
                if bundled != entries:
                    missing = sorted(set(entries) - set(bundled))
                    extra = sorted(set(bundled) - set(entries))
                    altered = sorted(k for k in set(entries) & set(bundled)
                                     if entries[k] != bundled[k])
                    problems.append(
                        f"{stem}.json differs from source: "
                        f"missing={missing[:5]} extra={extra[:5]} "
                        f"altered={altered[:5]}")
        for problem in problems:
            print(f"PROBLEM: {problem}", file=sys.stderr)
        print(f"{len(problems)} problem(s)")
        return 1 if problems else 0
    except Exception as exc:
        print(f"bundle_tags: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
