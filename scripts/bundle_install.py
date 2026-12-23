#!/usr/bin/env python3
"""Install-time fetch wiring plan, as runnable orchestration code.

This slice is the plan + the driver; it deliberately does NOT touch
src/server.rs or any shared caller (integrator-only, under
/tmp/shared-callers.lock). What the integrator wires, and where:

  1. First run / install step (before GeneratorData::load is ever
     called): run this script (or its steps) once. It is idempotent
     and offline-tolerant after the first success: a verified jar +
     manifest-complete bundle means zero network.
  2. Server startup: resolve the bundle dir (env VELORS_BUNDLE_DIR,
     else <data_dir>/worldgen-bundle, else .local-bundle/
     worldgen-bundle for dev), verify with bundle_manifest.py logic,
     and only then call GeneratorData::load(bundle_dir, registry).
     Registry comes from prepared facts.json
     (load_registry_with_flags); if facts.json / block_flags.json /
     presets are absent the server must log the data-parked reason
     and keep the native fallback -- never fabricate bundle data.
  3. README bottom (integrator, preserving EXBY's README design):
     state officially that velors downloads the full vanilla bundle
     from Mojang's official source at install time, uses it locally,
     and does not redistribute Mojang files. Exact text: README_TEXT
     below (print with --readme-text).

Pipeline steps (each owned by its own scripts/bundle_*.py slice):
  fetch      bundle_fetch.py        pinned 26.3 jar, sha1/size pins
  convert    bundle_convert.py      datapack -> id->text maps
  tags       bundle_tags.py         tag maps + validation (fixes the
                                    empty feature_tags defect)
  structures bundle_structures.py    structure/minecraft/**.nbt
  flags      bundle_block_flags.py  needs prepared facts.json
  presets    bundle_biome_parameters.py  needs biome_parameters
                                    report or quantized presets.json
  manifest   bundle_manifest.py     hashes + loader inventory
  gitignore  bundle_gitignore.py    integrator applies entries

Steps whose inputs are data-parked (facts.json, biome_parameters
report, blocks/ Java exports, structure-blocks.json) are reported
as PARKED with the exact missing input, never faked and never
silently skipped. Exit code: 0 = every runnable step succeeded
(parked steps listed), 1 = a runnable step failed, 2 = usage.

Usage:
  bundle_install.py [--root .] [--bundle-dir .local-bundle]
                    [--facts <prepared>/facts.json]
                    [--biome-report overworld=<report.json>]...
                    [--skip-fetch] [--plan] [--readme-text]
"""
import argparse
import os
import subprocess
import sys

README_TEXT = """\
## Vanilla data bundle

velors downloads the full vanilla data bundle from Mojang's official
source at install time and uses it locally. Mojang's files are not
included in this repository and are not redistributed with velors;
the bundle is fetched on your machine, verified against pinned
hashes, and kept in a local, gitignored directory.
"""

# (step, script, parked-input description or None if always runnable)
STEPS = (
    ("fetch", "bundle_fetch.py", None),
    ("convert", "bundle_convert.py", None),
    ("tags", "bundle_tags.py", None),
    ("structures", "bundle_structures.py", None),
    ("flags", "bundle_block_flags.py",
     "prepared facts.json (horizon-prepare export over the pinned jar)"),
    ("presets", "bundle_biome_parameters.py",
     "biome_parameters report (vanilla data generator) or presets.json"),
    ("manifest", "bundle_manifest.py", None),
)


def run_step(root, script, argv):
    cmd = [sys.executable, os.path.join(root, "scripts", script), *argv]
    print(f"+ {' '.join(cmd)}")
    return subprocess.run(cmd, cwd=root).returncode


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--root", default=".")
    ap.add_argument("--bundle-dir", default=".local-bundle",
                    help="local-only dir holding jar + worldgen-bundle/")
    ap.add_argument("--facts", default=None,
                    help="prepared facts.json, enables the flags step")
    ap.add_argument("--biome-report", action="append", default=[],
                    metavar="NAME=PATH",
                    help="biome_parameters report, e.g. overworld=report.json")
    ap.add_argument("--skip-fetch", action="store_true",
                    help="jar already present (still pin-verified)")
    ap.add_argument("--plan", action="store_true",
                    help="print the wiring plan and exit")
    ap.add_argument("--readme-text", action="store_true",
                    help="print the README-bottom statement for the integrator")
    args = ap.parse_args(argv)
    if args.readme_text:
        print(README_TEXT)
        return 0
    if args.plan:
        print(__doc__)
        return 0
    root = os.path.abspath(args.root)
    bundle = os.path.join(args.bundle_dir, "worldgen-bundle")
    jar = os.path.join(args.bundle_dir, "server-26.3.jar")
    parked, failed = [], []
    plan = [
        ("fetch", ["--dest", args.bundle_dir] +
         (["--check"] if args.skip_fetch else [])),
        ("convert", ["--jar", jar, "--out", bundle]),
        ("tags", ["--convert", "--jar", jar, "--bundle", bundle]),
        ("structures", ["--jar", jar, "--out", bundle]),
    ]
    if args.facts:
        plan.append(("flags", ["--facts", args.facts,
                               "--out", os.path.join(bundle, "block_flags.json")]))
    else:
        parked.append(("flags", STEPS[4][2]))
    if args.biome_report:
        for spec in args.biome_report:
            name, _, path = spec.partition("=")
            if not path:
                print(f"bad --biome-report {spec!r}, want NAME=PATH",
                      file=sys.stderr)
                return 2
            plan.append(("presets", ["--report", path, "--name", name,
                                     "--bundle", bundle]))
    else:
        parked.append(("presets", STEPS[5][2]))
    plan.append(("manifest", ["--bundle", bundle, "--write"]))
    scripts = {step: script for step, script, _ in STEPS}
    for step, step_argv in plan:
        if run_step(root, scripts[step], step_argv) != 0:
            failed.append(step)
            break  # later steps depend on this one's output
    for step, reason in parked:
        print(f"PARKED {step}: needs {reason}")
    if failed:
        print(f"bundle_install: step failed: {failed}", file=sys.stderr)
        return 1
    print("bundle_install: runnable steps done; "
          f"{len(parked)} parked step(s) listed above. "
          "Integrator: wire bundle dir resolution + GeneratorData::load "
          "in shared callers, apply gitignore entries, add README text.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
