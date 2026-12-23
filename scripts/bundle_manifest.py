#!/usr/bin/env python3
"""Bundle manifest + hash verification against GeneratorData::load.

Writes/verifies <bundle>/bundle-manifest.json: provenance (Mojang
official source, pinned version + server jar sha1/size), and for
every bundle file its sha256, size, and -- for id->text maps -- entry
count. The manifest is the install-time integrity contract: fetch
(scripts/bundle_fetch.py) pins the jar, conversion is deterministic,
and this file proves the on-disk bundle is exactly what conversion
produced, with nothing truncated, stale, or hand-edited.

Inventory is derived from crates/horizon-world/src/worldgen/
generator/data.rs GeneratorData::load, not from whatever happens to
be on disk:
  REQUIRED (load hard-errors without them):
    block_flags.json (array; length must equal registry.len()),
    noises/densities/rules/conditions/settings/carvers/biomes/
    biome_tags/block_tags/world_presets .json (id->text maps)
  OPTIONAL (absent = subsystem off; present-but-partial is the
  dangerous case and is flagged):
    presets.json OR biome_parameters/*.json (preset biome sources),
    features+placed_features (both or neither: decoration),
    feature_tags/fluid_tags/state_providers,
    structures+structure_sets+template_pools (all three or none),
    processor_lists + blocks/structure-blocks.json +
    structure/minecraft/**.nbt (template placement),
    blocks/{block-properties,cached-collision,cached-support}.nbt +
    blocks/{survival-rules,survival-extra-definitions,
    placement-definitions}.json (all six or none: BlockBehavior),
    carvers_left_out.json, and block-behaviours.json in the bundle's
    PARENT dir (data.rs reads dir.parent()/block-behaviours.json).
  Prepared-resources facts.json is NOT part of the bundle dir but is
  reported when --facts is given, since registry + block_flags both
  derive from it.

--write records the manifest; --verify (default) recomputes hashes,
re-checks the inventory, and exits 1 listing every missing required
file, partial optional group, hash mismatch, or unlisted extra file.
No PASS claim is made about generation correctness -- this verifies
bytes and completeness against the loader contract only.
"""
import argparse
import hashlib
import json
import os
import sys

VERSION = "26.3"
SERVER_SHA1 = "33680f5f2ac32864d6d7cf5e56a705fdb3e05f4c"
SERVER_SIZE = 62_294_556
MANIFEST_NAME = "bundle-manifest.json"

REQUIRED_MAPS = ("noises", "densities", "rules", "conditions", "settings",
                 "carvers", "biomes", "biome_tags", "block_tags",
                 "world_presets")
OPTIONAL_GROUPS = {
    "decoration (features+placed_features)":
        ("features.json", "placed_features.json"),
    "structure bundles (structures+sets+pools)":
        ("structures.json", "structure_sets.json", "template_pools.json"),
    "block behavior (blocks/ six files)":
        ("blocks/block-properties.nbt", "blocks/cached-collision.nbt",
         "blocks/cached-support.nbt", "blocks/survival-rules.json",
         "blocks/survival-extra-definitions.json",
         "blocks/placement-definitions.json"),
}
OPTIONAL_SINGLE = ("presets.json", "feature_tags.json", "fluid_tags.json",
                   "state_providers.json", "processor_lists.json",
                   "blocks/structure-blocks.json", "carvers_left_out.json")


def sha256_of(path):
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def scan(bundle_dir):
    """{relpath: {sha256, size, entries?}} for every bundle file."""
    found = {}
    for dirpath, _dirs, files in os.walk(bundle_dir):
        for name in files:
            if name == MANIFEST_NAME or name.endswith(".part"):
                continue
            full = os.path.join(dirpath, name)
            rel = os.path.relpath(full, bundle_dir).replace(os.sep, "/")
            info = {"sha256": sha256_of(full), "size": os.path.getsize(full)}
            if rel.endswith(".json") and "/" not in rel:
                try:
                    with open(full, encoding="utf-8") as fh:
                        parsed = json.load(fh)
                    if isinstance(parsed, (dict, list)):
                        info["entries"] = len(parsed)
                except Exception:
                    info["entries"] = None  # unparseable: verify flags it
            found[rel] = info
    return found


def inventory_problems(bundle_dir, found):
    problems = []
    if "block_flags.json" not in found:
        problems.append("REQUIRED missing: block_flags.json "
                        "(from facts.json; bundle_block_flags.py)")
    for stem in REQUIRED_MAPS:
        if stem + ".json" not in found:
            problems.append(f"REQUIRED missing: {stem}.json")
        elif not found[stem + ".json"].get("entries"):
            problems.append(f"REQUIRED map empty/unparseable: {stem}.json")
    for group, members in OPTIONAL_GROUPS.items():
        present = [m for m in members if m in found]
        if 0 < len(present) < len(members):
            problems.append(f"PARTIAL optional group {group}: "
                            f"present={present} (loader treats as absent)")
    has_presets = "presets.json" in found or any(
        r.startswith("biome_parameters/") and r.endswith(".json")
        for r in found)
    if not has_presets:
        problems.append("OPTIONAL absent: presets.json/biome_parameters/ "
                        "(preset biome sources hit MissingPreset)")
    if not any(r.startswith("structure/minecraft/") and r.endswith(".nbt")
               for r in found):
        problems.append("OPTIONAL absent: structure/minecraft/**.nbt "
                        "(templates resolve empty; bundle_structures.py)")
    parent_behaviours = os.path.join(
        os.path.dirname(os.path.abspath(bundle_dir)), "block-behaviours.json")
    if not os.path.isfile(parent_behaviours):
        problems.append("OPTIONAL absent: ../block-behaviours.json "
                        "(parent of bundle dir; prepared-resources export)")
    return problems


def build_manifest(bundle_dir):
    return {
        "format": 1,
        "source": "Mojang official (piston-meta/piston-data.mojang.com), "
                  "fetch-at-install, local-only, not redistributed",
        "minecraft_version": VERSION,
        "server_jar": {"file": f"server-{VERSION}.jar",
                       "sha1": SERVER_SHA1, "size": SERVER_SIZE},
        "files": scan(bundle_dir),
    }


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--bundle", default=".local-bundle/worldgen-bundle")
    ap.add_argument("--write", action="store_true", help="record manifest")
    ap.add_argument("--verify", action="store_true",
                    help="verify against manifest + loader inventory (default)")
    ap.add_argument("--facts", default=None,
                    help="also report prepared facts.json presence/hash")
    args = ap.parse_args(argv)
    try:
        if args.write:
            manifest = build_manifest(args.bundle)
            dest = os.path.join(args.bundle, MANIFEST_NAME)
            tmp = dest + ".part"
            with open(tmp, "w", encoding="utf-8") as fh:
                json.dump(manifest, fh, indent=2, sort_keys=True)
                fh.write("\n")
            os.replace(tmp, dest)
            print(f"wrote {dest}: {len(manifest['files'])} files hashed")
            for problem in inventory_problems(args.bundle, manifest["files"]):
                print(f"NOTE: {problem}")
            return 0
        found = scan(args.bundle)
        problems = inventory_problems(args.bundle, found)
        manifest_path = os.path.join(args.bundle, MANIFEST_NAME)
        if os.path.isfile(manifest_path):
            with open(manifest_path, encoding="utf-8") as fh:
                recorded = json.load(fh)
            if recorded.get("server_jar", {}).get("sha1") != SERVER_SHA1:
                problems.append("manifest server jar pin differs from "
                                "bundle_fetch.py pins")
            for rel, info in recorded.get("files", {}).items():
                if rel not in found:
                    problems.append(f"manifest file missing on disk: {rel}")
                elif found[rel]["sha256"] != info["sha256"]:
                    problems.append(f"hash mismatch: {rel}")
            for rel in found:
                if rel not in recorded.get("files", {}):
                    problems.append(f"unlisted extra file: {rel}")
        else:
            problems.append(f"no {MANIFEST_NAME} (run --write after conversion)")
        if args.facts:
            if os.path.isfile(args.facts):
                print(f"facts.json: {args.facts} "
                      f"sha256={sha256_of(args.facts)}")
            else:
                problems.append(f"facts.json absent: {args.facts} "
                                f"(registry/block_flags data-parked)")
        templates = [r for r in found if r.startswith("structure/")]
        for rel in sorted(found):
            if rel.startswith("structure/"):
                continue  # 1,511 templates: summarized, hashes still checked
            info = found[rel]
            entries = f" entries={info['entries']}" if "entries" in info else ""
            print(f"{rel}: {info['size']} bytes{entries}")
        if templates:
            print(f"structure/**.nbt: {len(templates)} templates, "
                  f"{sum(found[r]['size'] for r in templates)} bytes")
        for problem in problems:
            print(f"PROBLEM: {problem}", file=sys.stderr)
        print(f"{len(found)} files, {len(problems)} problem(s)")
        return 1 if problems else 0
    except Exception as exc:
        print(f"bundle_manifest: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
