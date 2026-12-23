#!/usr/bin/env python3
"""Convert the vanilla datapack into GeneratorData's worldgen-bundle maps.

Target format (crates/horizon-world/src/worldgen/generator/data.rs,
GeneratorData::load): a bundle directory whose files are JSON objects
mapping a canonical resource id ("minecraft:plains") to that
resource's JSON *text* (a string, not a nested object). Required maps
read via read_bundle (missing file = load error):

  noises        <- data/minecraft/worldgen/noise/**
  densities     <- data/minecraft/worldgen/density_function/**
  rules         <- data/minecraft/worldgen/material_rule/**
  conditions    <- data/minecraft/worldgen/material_condition/**
  settings      <- data/minecraft/worldgen/noise_settings/**
  carvers       <- data/minecraft/worldgen/carver/**
  biomes        <- data/minecraft/worldgen/biome/**
  biome_tags    <- data/minecraft/tags/worldgen/biome/**
  block_tags    <- data/minecraft/tags/block/**
  world_presets <- data/minecraft/worldgen/world_preset/**

Optional maps read via read_optional_bundle (absent = feature off,
present-but-partial can still disable a subsystem, so emit all):

  features        <- data/minecraft/worldgen/feature/**
  placed_features <- data/minecraft/worldgen/placed_feature/**
  feature_tags    <- data/minecraft/tags/worldgen/feature/**
  fluid_tags      <- data/minecraft/tags/fluid/**
  state_providers <- data/minecraft/worldgen/block_state_provider/**
  structures      <- data/minecraft/worldgen/structure/**
  structure_sets  <- data/minecraft/worldgen/structure_set/**
  template_pools  <- data/minecraft/worldgen/template_pool/**
  processor_lists <- data/minecraft/worldgen/processor_list/**

That is the 11th map question: presets.json is also read (optional)
but is NOT derivable from the datapack -- worldgen/
multi_noise_biome_source_parameter_list/{overworld,nether}.json are
stubs ({"preset": "minecraft:overworld"}); the quantized tables come
from biome_parameters reports. See scripts/bundle_biome_parameters.py.
Likewise block_flags.json (required array, not a map) comes from
prepared facts.json: scripts/bundle_block_flags.py. Structure NBT
templates: scripts/bundle_structures.py. Tag semantics/validation:
scripts/bundle_tags.py (this file only maps tag files verbatim, like
every other map; GeneratorData::build_tags resolves them).

Source: either an extracted datapack dir (--datapack, containing
data/minecraft/**) or the pinned server jar directly (--jar): the
bundler jar nests META-INF/versions/26.3/server-26.3.jar, whose
data/minecraft/** tree is read in memory. Ids are the path under the
registry dir minus .json, namespaced "minecraft:"; nested paths keep
their slashes (minecraft:end/islands). Values are the file text
verbatim (UTF-8, BOM stripped -- serde_json rejects a BOM).

Output is local-only and gitignored (Mojang data, fetch-at-install;
never committed/redistributed). Writes are atomic per file and the
run prints per-map entry counts so a truncated conversion is visible.

Usage:
  bundle_convert.py [--jar .local-bundle/server-26.3.jar |
                     --datapack .local-bundle/datapack]
                    [--out .local-bundle/worldgen-bundle] [--dry-run]
"""
import argparse
import io
import json
import os
import sys
import zipfile

# bundle file stem -> datapack dir under data/minecraft/
MAPS = {
    # required by GeneratorData::load
    "noises": "worldgen/noise",
    "densities": "worldgen/density_function",
    "rules": "worldgen/material_rule",
    "conditions": "worldgen/material_condition",
    "settings": "worldgen/noise_settings",
    "carvers": "worldgen/carver",
    "biomes": "worldgen/biome",
    "biome_tags": "tags/worldgen/biome",
    "block_tags": "tags/block",
    "world_presets": "worldgen/world_preset",
    # optional, but emit all so no subsystem is half-present
    "features": "worldgen/feature",
    "placed_features": "worldgen/placed_feature",
    "feature_tags": "tags/worldgen/feature",
    "fluid_tags": "tags/fluid",
    "state_providers": "worldgen/block_state_provider",
    "structures": "worldgen/structure",
    "structure_sets": "worldgen/structure_set",
    "template_pools": "worldgen/template_pool",
    "processor_lists": "worldgen/processor_list",
}
REQUIRED = ("noises", "densities", "rules", "conditions", "settings",
            "carvers", "biomes", "biome_tags", "block_tags", "world_presets")


def _clean(text):
    return text.lstrip("\ufeff")


def read_datapack_dir(root):
    """{relative path under data/minecraft/: text} for every .json file."""
    base = os.path.join(root, "data", "minecraft")
    if not os.path.isdir(base):
        raise ValueError(f"no data/minecraft under datapack dir: {root}")
    out = {}
    for dirpath, _dirs, files in os.walk(base):
        for name in files:
            if name.endswith(".json"):
                full = os.path.join(dirpath, name)
                rel = os.path.relpath(full, base).replace(os.sep, "/")
                with open(full, encoding="utf-8") as fh:
                    out[rel] = _clean(fh.read())
    return out


def read_jar(jar_path):
    """Same mapping, from the bundler jar's nested server jar."""
    with zipfile.ZipFile(jar_path) as outer:
        inner = [n for n in outer.namelist()
                 if n.startswith("META-INF/versions/") and n.endswith(".jar")]
        if len(inner) != 1:
            raise ValueError(f"expected one nested server jar, found {inner}")
        blob = outer.read(inner[0])
    out = {}
    prefix = "data/minecraft/"
    with zipfile.ZipFile(io.BytesIO(blob)) as inner_zip:
        for name in inner_zip.namelist():
            if name.startswith(prefix) and name.endswith(".json"):
                out[name[len(prefix):]] = _clean(
                    inner_zip.read(name).decode("utf-8"))
    if not out:
        raise ValueError("nested jar has no data/minecraft/**.json")
    return out


def build_maps(files):
    """{stem: {id: json_text}}; every value must itself parse as JSON."""
    maps = {}
    for stem, sub in MAPS.items():
        prefix = sub + "/"
        entries = {}
        for rel, text in sorted(files.items()):
            if rel.startswith(prefix) and rel.endswith(".json"):
                rid = "minecraft:" + rel[len(prefix):-len(".json")]
                json.loads(text)  # refuse to bundle unparseable resources
                entries[rid] = text
        maps[stem] = entries
    return maps


def write_maps(maps, out_dir, dry_run=False):
    if not dry_run:
        os.makedirs(out_dir, exist_ok=True)
    for stem in MAPS:
        entries = maps[stem]
        tag = "required" if stem in REQUIRED else "optional"
        print(f"{stem}.json: {len(entries)} entries ({tag})")
        if stem in REQUIRED and not entries:
            raise ValueError(f"required map {stem} is empty; wrong datapack?")
        if dry_run:
            continue
        dest = os.path.join(out_dir, stem + ".json")
        tmp = dest + ".part"
        with open(tmp, "w", encoding="utf-8") as fh:
            json.dump(entries, fh, ensure_ascii=False, sort_keys=True)
            fh.write("\n")
        os.replace(tmp, dest)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    src = ap.add_mutually_exclusive_group()
    src.add_argument("--jar", default=None, help="pinned server jar (bundler)")
    src.add_argument("--datapack", default=None,
                     help="extracted datapack dir containing data/minecraft/")
    ap.add_argument("--out", default=".local-bundle/worldgen-bundle")
    ap.add_argument("--dry-run", action="store_true", help="count only, write nothing")
    args = ap.parse_args(argv)
    try:
        if args.datapack:
            files = read_datapack_dir(args.datapack)
        else:
            files = read_jar(args.jar or ".local-bundle/server-26.3.jar")
        print(f"source: {len(files)} JSON files under data/minecraft/")
        write_maps(build_maps(files), args.out, args.dry_run)
        print("note: presets.json + block_flags.json are not datapack-derived; "
              "see bundle_biome_parameters.py / bundle_block_flags.py")
        return 0
    except Exception as exc:
        print(f"bundle_convert: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
