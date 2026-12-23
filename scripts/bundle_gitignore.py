#!/usr/bin/env python3
"""Gitignore entries for the local-only vanilla bundle.

Rule (EXBY decision): the full vanilla bundle is downloaded from
Mojang's official source at install time, used locally, and stated
officially at the bottom of the README. Mojang files are never
committed or redistributed in the public repo -- the same rule
Horizon's AGENTS.md states ("Never commit Mojang files"). So every
path the bundle tooling creates must be gitignored before the first
fetch, not after an accidental `git add -A`.

This slice owns the entry list only. .gitignore is a shared file:
per the per-file ownership model it is edited by the integrator
under /tmp/shared-callers.lock, so this tool defaults to --print /
--check and only writes with an explicit --apply (integrator runs
it, or pastes --print output). Applying is idempotent: existing
lines are kept, missing ones appended under a marked header, and
nothing is ever removed or reordered.

Entries cover, in order:
  .local-bundle/          pinned server jar + extracted datapack +
                          worldgen-bundle/ + prepared exports
  worldgen-bundle/        bundle dir if placed at repo root
  worldgen-bundle-src/    scratch extraction dir seen in the tree
  biome_parameters/       data-generator reports (Mojang-derived)
  facts.json etc.         prepared-resources exports, wherever the
                          integrator drops them (root-level names
                          only; a bare facts.json pattern would also
                          hide legit test fixtures in subdirs, so
                          these are anchored with a leading /)
  *.part                  atomic-write temp files from bundle_*.py
"""
import argparse
import os
import sys

HEADER = "# Vanilla bundle (Mojang official, fetch-at-install, local-only; " \
         "never commit/redistribute)"
ENTRIES = [
    ".local-bundle/",
    "worldgen-bundle/",
    "worldgen-bundle-src/",
    "biome_parameters/",
    "/facts.json",
    "/block-behaviours.json",
    "/gameplay-facts.json",
    "/block-tags.json",
    "/cached-collision.nbt",
    "/block_flags.json",
    "/presets.json",
    "*.part",
]


def read_lines(path):
    if not os.path.isfile(path):
        return []
    with open(path, encoding="utf-8") as fh:
        return fh.read().splitlines()


def missing_entries(lines):
    present = {line.strip() for line in lines}
    return [entry for entry in ENTRIES if entry not in present]


def apply(path):
    lines = read_lines(path)
    missing = missing_entries(lines)
    if not missing:
        print(f"{path}: all {len(ENTRIES)} bundle entries already present")
        return 0
    with open(path, "a", encoding="utf-8") as fh:
        if lines and lines[-1].strip():
            fh.write("\n")
        if HEADER not in lines:
            fh.write(HEADER + "\n")
        for entry in missing:
            fh.write(entry + "\n")
    print(f"{path}: appended {len(missing)} entries: {missing}")
    return 0


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--gitignore", default=".gitignore")
    mode = ap.add_mutually_exclusive_group()
    mode.add_argument("--print", action="store_true", dest="print_entries",
                      help="print the block for the integrator to paste")
    mode.add_argument("--check", action="store_true",
                      help="exit 1 if any entry is missing (default)")
    mode.add_argument("--apply", action="store_true",
                      help="append missing entries (integrator, shared file)")
    args = ap.parse_args(argv)
    if args.print_entries:
        print(HEADER)
        print("\n".join(ENTRIES))
        return 0
    if args.apply:
        return apply(args.gitignore)
    missing = missing_entries(read_lines(args.gitignore))
    if missing:
        print(f"{args.gitignore}: missing bundle entries: {missing}",
              file=sys.stderr)
        print("integrator: run scripts/bundle_gitignore.py --apply "
              "(shared file, /tmp/shared-callers.lock)", file=sys.stderr)
        return 1
    print(f"{args.gitignore}: all {len(ENTRIES)} bundle entries present")
    return 0


if __name__ == "__main__":
    sys.exit(main())
