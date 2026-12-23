#!/usr/bin/env python3
"""Handle biome_parameters reports and presets.json for the bundle.

What GeneratorData::load actually accepts (generator/data.rs +
generator.rs quantize_parameter_report + biome_source/runtime.rs):
  * presets.json (optional bundle map): id -> JSON text of a quantized
    table: [{"coordinates": [[lo,hi] x6], "offset": int,
    "biome": "minecraft:plains"}, ...]. BiomeSourceDefinition::Preset
    resolves ONLY from this table (MissingPreset otherwise); it does
    not execute vanilla's built-in preset builders.
  * biome_parameters/<name>.json (optional bundle subdir): a
    data-generator report {"biomes": [{"biome": ..., "parameters":
    {temperature, humidity, continentalness, erosion, depth,
    weirdness, offset}}, ...]}; load quantizes each report into
    presets["minecraft:<name>"] if presets.json lacks that id.
    Quantization is vanilla Climate.quantizeCoord: f32 value *
    10000.0, truncating toward zero (climate.rs quantize).

What the datapack does NOT give us: data/minecraft/worldgen/
multi_noise_biome_source_parameter_list/{overworld,nether}.json are
stubs -- {"preset": "minecraft:overworld"} -- naming a code-built
table (OverworldBiomeBuilder / NetherBiomeBuilder in vanilla), not
the table itself. So presets cannot be converted from the jar's
datapack; they must come from a data-generator biome_parameters
report (vanilla --reports, needs Java 25 + the pinned jar) or an
already-quantized presets.json from prepared resources. Fabricating
climate ranges would change biome placement silently: refused.

This slice therefore:
  * --report <file> --name overworld: validate a report and emit it
    as biome_parameters/<name>.json verbatim (load quantizes it), or
    with --quantize emit/merge presets.json exactly as
    quantize_parameter_report would (f32 arithmetic replicated).
  * --check-bundle <dir>: report which of presets.json /
    biome_parameters/*.json exist, which preset ids they cover, and
    which world_presets biome sources would hit MissingPreset.
  * --explain: print this contract (default with no action).

Known preset ids in vanilla 26.3 datapack stubs: minecraft:overworld,
minecraft:nether. World presets referencing a preset biome source
need that id covered before GeneratorData can resolve them.
"""
import argparse
import json
import os
import struct
import sys

AXES = ("temperature", "humidity", "continentalness",
        "erosion", "depth", "weirdness")
KNOWN_PRESETS = ("minecraft:overworld", "minecraft:nether")


def f32(x):
    return struct.unpack("f", struct.pack("f", float(x)))[0]


def quantize(value):
    """Vanilla quantizeCoord / climate.rs quantize: f32 * 10000, trunc."""
    return int(f32(f32(value) * f32(10000.0)))


def quantize_report(report):
    """Replicate generator.rs quantize_parameter_report exactly."""
    entries = []
    for entry in report["biomes"]:
        params = entry["parameters"]
        coords = []
        for key in AXES:
            value = params[key]
            if isinstance(value, list):
                if len(value) != 2:
                    raise ValueError(f"parameter {key}: range must have 2 ends")
                coords.append([quantize(value[0]), quantize(value[1])])
            elif isinstance(value, (int, float)):
                q = quantize(value)
                coords.append([q, q])
            else:
                raise ValueError(f"parameter {key}: not a number/range")
        entries.append({"coordinates": coords,
                        "offset": quantize(params["offset"]),
                        "biome": entry["biome"]})
    return entries


def validate_report(report):
    if not isinstance(report.get("biomes"), list) or not report["biomes"]:
        raise ValueError("report: missing/empty 'biomes' array")
    quantize_report(report)  # raises on any malformed parameter
    return len(report["biomes"])


def check_bundle(bundle_dir):
    covered = {}
    presets_path = os.path.join(bundle_dir, "presets.json")
    if os.path.isfile(presets_path):
        with open(presets_path, encoding="utf-8") as fh:
            for pid, text in json.load(fh).items():
                covered[pid] = f"presets.json ({len(json.loads(text))} entries)"
    reports_dir = os.path.join(bundle_dir, "biome_parameters")
    if os.path.isdir(reports_dir):
        for name in sorted(os.listdir(reports_dir)):
            if name.endswith(".json"):
                pid = "minecraft:" + name[:-5]
                covered.setdefault(pid, f"biome_parameters/{name} (report)")
    print(f"bundle: {bundle_dir}")
    for pid in KNOWN_PRESETS:
        print(f"  {pid}: {covered.get(pid, 'MISSING -> MissingPreset at resolve')}")
    for pid, src in sorted(covered.items()):
        if pid not in KNOWN_PRESETS:
            print(f"  {pid}: {src}")
    return 0 if all(p in covered for p in KNOWN_PRESETS) else 1


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--report", default=None, help="biome_parameters report JSON")
    ap.add_argument("--name", default=None, help="preset name, e.g. overworld")
    ap.add_argument("--bundle", default=".local-bundle/worldgen-bundle")
    ap.add_argument("--quantize", action="store_true",
                    help="merge quantized table into presets.json instead of "
                         "copying the report into biome_parameters/")
    ap.add_argument("--check-bundle", action="store_true")
    ap.add_argument("--explain", action="store_true")
    args = ap.parse_args(argv)
    try:
        if args.check_bundle:
            return check_bundle(args.bundle)
        if args.report:
            if not args.name:
                print("bundle_biome_parameters: --name required with --report",
                      file=sys.stderr)
                return 2
            with open(args.report, encoding="utf-8") as fh:
                report = json.load(fh)
            count = validate_report(report)
            pid = "minecraft:" + args.name.removeprefix("minecraft:")
            if args.quantize:
                os.makedirs(args.bundle, exist_ok=True)
                path = os.path.join(args.bundle, "presets.json")
                presets = {}
                if os.path.isfile(path):
                    with open(path, encoding="utf-8") as fh:
                        presets = json.load(fh)
                presets[pid] = json.dumps(quantize_report(report))
                tmp = path + ".part"
                with open(tmp, "w", encoding="utf-8") as fh:
                    json.dump(presets, fh, sort_keys=True)
                    fh.write("\n")
                os.replace(tmp, path)
                print(f"{pid}: {count} entries quantized into {path}")
            else:
                dest_dir = os.path.join(args.bundle, "biome_parameters")
                os.makedirs(dest_dir, exist_ok=True)
                dest = os.path.join(dest_dir, args.name.removeprefix("minecraft:") + ".json")
                tmp = dest + ".part"
                with open(tmp, "w", encoding="utf-8") as fh:
                    json.dump(report, fh)
                    fh.write("\n")
                os.replace(tmp, dest)
                print(f"{pid}: report ({count} biomes) -> {dest} "
                      f"(GeneratorData::load quantizes it)")
            return 0
        print(__doc__)
        return 0
    except Exception as exc:
        print(f"bundle_biome_parameters: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
