#!/usr/bin/env python3
"""Copy structure template NBTs into the worldgen bundle.

Consumer contract (crates/horizon-world/src/worldgen/structure.rs,
TemplateStore/template_path + generator/data.rs): templates load
lazily from <bundle>/structure/<namespace>/<path>.nbt, gzip-compressed
NBT, keyed by template id "minecraft:village/plains/houses/..." ->
structure/minecraft/village/plains/houses/....nbt. A missing template
is NOT an error at load: StructureTemplateManager.getOrCreate
semantics make it an empty template, so a partial copy degrades
structures silently -- hence this tool counts and verifies every file.

Source: data/minecraft/structure/**/*.nbt in the datapack (1,511
files in the pinned 26.3 jar) or straight from the bundler jar's
nested server jar. Files are copied byte-for-byte (they are already
gzip NBT; re-compressing would only risk divergence), each checked
for the gzip magic and a full decompress whose first tag byte is a
compound (0x0A). Path traversal segments (".", "..") are refused,
mirroring template_path.

What this does NOT provide (integrator/data-parked, stated plainly):
  * blocks/structure-blocks.json -- GeneratorData only builds
    StructureResources when that Java-exported file exists; without
    it templates sit unused even if copied perfectly.
  * processor_lists.json -- a bundle map, emitted by
    scripts/bundle_convert.py, not by this slice.
  * structures/structure_sets/template_pools maps -- same, converter.
So: NBT copying is necessary, not sufficient, for live structures.

Output is local-only/gitignored Mojang data (fetch-at-install).

Usage:
  bundle_structures.py [--jar .local-bundle/server-26.3.jar |
                        --datapack .local-bundle/datapack]
                       [--out .local-bundle/worldgen-bundle]
                       [--check-only]   # verify an existing copy
"""
import argparse
import gzip
import io
import os
import sys
import zipfile

PREFIX = "data/minecraft/structure/"


def check_nbt(blob, label):
    if blob[:2] != b"\x1f\x8b":
        raise ValueError(f"{label}: not gzip (magic {blob[:2].hex()})")
    raw = gzip.decompress(blob)
    if not raw or raw[0] != 0x0A:
        raise ValueError(f"{label}: decompressed NBT does not start with compound tag")
    return len(raw)


def read_jar(jar_path):
    with zipfile.ZipFile(jar_path) as outer:
        inner = [n for n in outer.namelist()
                 if n.startswith("META-INF/versions/") and n.endswith(".jar")]
        if len(inner) != 1:
            raise ValueError(f"expected one nested server jar, found {inner}")
        blob = outer.read(inner[0])
    out = {}
    with zipfile.ZipFile(io.BytesIO(blob)) as inner_zip:
        for name in inner_zip.namelist():
            if name.startswith(PREFIX) and name.endswith(".nbt"):
                out[name[len(PREFIX):]] = inner_zip.read(name)
    return out


def read_datapack(root):
    base = os.path.join(root, "data", "minecraft", "structure")
    if not os.path.isdir(base):
        raise ValueError(f"no data/minecraft/structure under {root}")
    out = {}
    for dirpath, _dirs, files in os.walk(base):
        for name in files:
            if name.endswith(".nbt"):
                full = os.path.join(dirpath, name)
                rel = os.path.relpath(full, base).replace(os.sep, "/")
                with open(full, "rb") as fh:
                    out[rel] = fh.read()
    return out


def safe_rel(rel):
    parts = rel.split("/")
    if any(p in ("", ".", "..") for p in parts) or not rel.endswith(".nbt"):
        raise ValueError(f"unsafe template path: {rel!r}")
    return rel


def copy_templates(templates, out_dir):
    dest_root = os.path.join(out_dir, "structure", "minecraft")
    total_raw = 0
    for rel, blob in sorted(templates.items()):
        safe_rel(rel)
        total_raw += check_nbt(blob, rel)
        dest = os.path.join(dest_root, *rel.split("/"))
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        tmp = dest + ".part"
        with open(tmp, "wb") as fh:
            fh.write(blob)
        os.replace(tmp, dest)
    print(f"copied {len(templates)} templates -> {dest_root} "
          f"({total_raw} bytes decompressed NBT, all gzip+compound verified)")
    print("note: live structures also need blocks/structure-blocks.json "
          "(Java-exported) + processor_lists/structures/structure_sets/"
          "template_pools maps (bundle_convert.py)")


def check_existing(out_dir):
    root = os.path.join(out_dir, "structure", "minecraft")
    if not os.path.isdir(root):
        print(f"missing: {root}")
        return 1
    count = 0
    for dirpath, _dirs, files in os.walk(root):
        for name in files:
            if name.endswith(".nbt"):
                with open(os.path.join(dirpath, name), "rb") as fh:
                    check_nbt(fh.read(), name)
                count += 1
    print(f"{root}: {count} templates, all gzip+compound verified")
    return 0 if count else 1


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    src = ap.add_mutually_exclusive_group()
    src.add_argument("--jar", default=None)
    src.add_argument("--datapack", default=None)
    ap.add_argument("--out", default=".local-bundle/worldgen-bundle")
    ap.add_argument("--check-only", action="store_true")
    args = ap.parse_args(argv)
    try:
        if args.check_only:
            return check_existing(args.out)
        templates = read_datapack(args.datapack) if args.datapack else \
            read_jar(args.jar or ".local-bundle/server-26.3.jar")
        if not templates:
            raise ValueError("no structure templates found in source")
        copy_templates(templates, args.out)
        return 0
    except Exception as exc:
        print(f"bundle_structures: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
