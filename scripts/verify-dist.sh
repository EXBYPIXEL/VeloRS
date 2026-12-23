#!/bin/bash
# verify-dist.sh — scripted artifact verification (B1/B2/B7 in
# docs/gaps-070/testing-builds.md). Run before every Telegram APK
# send and in CI after each build job.
#
# Checks (each prints PASS/FAIL; exit 1 if any FAIL):
#   version sync   Cargo.toml version == AndroidManifest
#                  versionName, versionCode present and > 0
#   APK            dist/bedrock-horizon.apk exists; lib/arm64-v8a/
#                  libpocketrust.so inside is ZIP_STORED
#                  (uncompressed, mmap-able), byte-identical
#                  (sha256) to target/aarch64-linux-android/
#                  release/libpocketrust.so when that exists
#                  (the 0.6.0 "repackaged old .so" trap), ELF
#                  aarch64, contains the Cargo version string;
#                  classes.dex + AndroidManifest.xml present
#   Linux/Windows  dist/bedrock-horizon-linux-x86_64 / dist/bedrock-horizon.exe
#                  contain the Cargo version string, have ELF/PE
#                  magic, and are sha256-identical to the target/
#                  binary when that exists (checked only when the
#                  file exists, unless --require)
#   APK signing    apksigner verify + zipalign -c when the SDK is
#                  present; signer cert SHA-256 must equal
#                  $BH_EXPECT_CERT when set (build-candidate.sh
#                  sets it — a fresh debug key cannot update-install
#                  over the phone's existing build), else WARN
#   helix/bundle   Helix payload in the APK (sidecar .so ZIP_STORED
#                  + ELF64-LE PIE aarch64, assets/helix data JSON
#                  parseable, licenses, payload-manifest.txt whose
#                  helix_commit + sha256 lines match the APK bytes
#                  exactly): FAIL when BH_INCLUDE_HELIX=1 and
#                  absent/partial/corrupt, FAIL when a payload is
#                  present but BH_INCLUDE_HELIX!=1 (opt-in Mojang-
#                  derived data must never ship unrequested; set
#                  BH_INCLUDE_HELIX=1 to verify such an APK),
#                  explicit named WARN when absent and not required
#                  -- never a silent/fake pass. Duplicate APK
#                  entries, unexpected assets/* entries, and any
#                  vanilla-bundle/server-jar entry inside the APK
#                  (fetch-at-install data is never redistributed)
#                  also FAIL in scope. Vanilla worldgen bundle on
#                  disk ($BH_WORLGEN_BUNDLE -- the runtime env --
#                  else $VELORS_BUNDLE_DIR, else
#                  .local-bundle/worldgen-bundle, else
#                  worldgen-bundle/): required loader files present,
#                  JSON-parseable and non-empty, no partial optional
#                  group, presets/biome_parameters + structure
#                  templates present, and bundle-manifest.json
#                  hashes/sizes matching disk with no missing/
#                  unlisted/.part files; FAIL when
#                  BH_REQUIRE_BUNDLE=1 and any of that fails, else
#                  explicit named WARN. Runtime/load correctness
#                  is still not proven here.
#   traps          warn about stale/diagnostic artifacts sitting
#                  next to the release files in dist/ (PocketRust.*,
#                  bedrock-horizon-test*.apk, an .idsig older than
#                  its APK); an artifact older
#                  than the newest source (src/, crates/, android/,
#                  scripts/, tools/helix-sidecar/, data/,
#                  horizon-resources/, Cargo.toml, Cargo.lock,
#                  build.rs; newest file named in INFO) FAILs when
#                  it is --require'd, else WARNs. build.rs counts: it
#                  sets the bedrock_horizon_gameplay cfg default,
#                  so an artifact older than it cannot be claimed
#                  to contain that default.
#
# Usage: scripts/verify-dist.sh [--require apk|linux|windows|all]
# Without --require, missing artifacts are SKIP, not FAIL (so a
# linux-only CI job can run it); version-sync always runs.
# Scoping: an artifact's hash/version checks FAIL only when that
# artifact is --require'd (or --require all, or no --require at
# all). With --require linux, a stale APK in dist/ WARNs instead
# of failing the linux verification, and vice versa. The APK
# signer-cert and internal versionCode checks still run either
# way and still FAIL whenever apk is in scope.
set -u
cd "$(dirname "$0")/.."
ROOT=$PWD
REQUIRE=""
if [ "${1:-}" = "--require" ]; then REQUIRE="${2:-all}"; fi

FAIL=0
pass() { echo "PASS $1"; }
fail() { echo "FAIL $1"; FAIL=1; }
skip() { echo "SKIP $1"; }
warn() { echo "WARN $1"; }
required() { [ "$REQUIRE" = "all" ] || [ "$REQUIRE" = "$1" ]; }
# An artifact is in scope for FAIL when it is explicitly
# --require'd, --require all, or no --require was given (legacy:
# check everything present). Out-of-scope artifact problems are
# still printed, as WARN, so a stale sibling artifact never
# blocks verifying the one artifact that was asked for.
in_scope() { [ -z "$REQUIRE" ] || required "$1"; }
fail_or_warn() { # artifact msg
  if in_scope "$1"; then fail "$2"; else warn "$2 (not --require'd; not failing)"; fi
}

# ---- version sync -------------------------------------------------
CARGO_VERSION=$(sed -n 's/^version[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' Cargo.toml | head -n1)
MANIFEST=android/AndroidManifest.xml
VERSION_NAME=$(sed -n 's/.*android:versionName="\([^"]*\)".*/\1/p' "$MANIFEST" | head -n1)
VERSION_CODE=$(sed -n 's/.*android:versionCode="\([^"]*\)".*/\1/p' "$MANIFEST" | head -n1)
if [ -z "$CARGO_VERSION" ]; then
  fail "version-sync: cannot read version from Cargo.toml"
elif [ "$CARGO_VERSION" = "$VERSION_NAME" ]; then
  pass "version-sync: Cargo.toml == AndroidManifest versionName == $CARGO_VERSION"
else
  fail "version-sync: Cargo.toml=$CARGO_VERSION AndroidManifest versionName=$VERSION_NAME (bump both together)"
fi
case "$VERSION_CODE" in
  ''|*[!0-9]*) fail "version-code: AndroidManifest versionCode='$VERSION_CODE' is not a positive integer" ;;
  0)           fail "version-code: AndroidManifest versionCode=0" ;;
  *)           pass "version-code: AndroidManifest versionCode=$VERSION_CODE (must increase every release or Android refuses the update)" ;;
esac

contains_version() { # file -> 0 if the Cargo version string is inside
  grep -a -q -F "$CARGO_VERSION" "$1"
}

# ---- APK ----------------------------------------------------------
APK=dist/bedrock-horizon.apk
if [ ! -f "$APK" ]; then
  if required apk; then fail "apk: $APK missing"; else skip "apk: $APK missing"; fi
else
  APK_STRICT=0; in_scope apk && APK_STRICT=1
  python3 - "$APK" "$CARGO_VERSION" "$APK_STRICT" <<'PY'
import hashlib, sys, zipfile
apk, version = sys.argv[1], sys.argv[2]
strict = sys.argv[3] == "1"  # apk in scope: problems FAIL, else WARN
fail = 0
def ok(msg): print("PASS apk:", msg)
def bad(msg):
    global fail
    if strict:
        fail = 1
        print("FAIL apk:", msg)
    else:
        print("WARN apk:", msg, "(not --require'd; not failing)")
try:
    z = zipfile.ZipFile(apk)
except Exception as e:
    bad(f"cannot open {apk} as zip: {e}")
    sys.exit(fail)
names = z.namelist()
for entry in ("classes.dex", "AndroidManifest.xml"):
    if entry in names: ok(f"{entry} present")
    else: bad(f"{entry} missing")
so = "lib/arm64-v8a/libpocketrust.so"
if so not in names:
    bad(f"{so} missing (entries: {names})")
    sys.exit(fail)
info = z.getinfo(so)
if info.compress_type == zipfile.ZIP_STORED:
    ok(f"{so} is ZIP_STORED (uncompressed, mmap-able)")
else:
    bad(f"{so} compress_type={info.compress_type}, must be ZIP_STORED (0) or Android cannot mmap it")
data = z.read(so)
digest = hashlib.sha256(data).hexdigest()
print(f"INFO apk: {so} {len(data)} bytes sha256={digest}")
if data[:4] != b"\x7fELF":
    bad("native lib is not ELF")
elif data[18:20] != (183).to_bytes(2, "little"):  # EM_AARCH64
    bad(f"native lib e_machine={int.from_bytes(data[18:20],'little')}, want 183 (aarch64)")
else:
    ok("native lib is ELF aarch64")
if version.encode() in data:
    ok(f"native lib contains version string {version}")
else:
    bad(f"native lib does not contain version string {version} (stale .so repackaged?)")
target = "target/aarch64-linux-android/release/libpocketrust.so"
try:
    with open(target, "rb") as f:
        tdigest = hashlib.sha256(f.read()).hexdigest()
    if tdigest == digest:
        ok(f"native lib sha256 matches {target}")
    else:
        bad(f"native lib sha256 {digest[:16]}... != {target} {tdigest[:16]}... (APK does not contain the just-built .so)")
except FileNotFoundError:
    print(f"SKIP apk: {target} not present, hash comparison skipped")
sys.exit(fail)
PY
  [ $? -ne 0 ] && FAIL=1
  # Signing + alignment, when the local SDK is available (CI sets
  # ANDROID_SDK_ROOT; a bare verify on a machine without the SDK
  # skips instead of failing).
  SDK="${ANDROID_SDK_ROOT:-${ANDROID_HOME:-$ROOT/tools/android-sdk}}"
  BT="$SDK/build-tools/34.0.0"
  if [ -z "${JAVA_HOME:-}" ] && [ -x "$ROOT/tools/jdk/bin/java" ]; then
    export JAVA_HOME="$ROOT/tools/jdk"
  fi
  [ -n "${JAVA_HOME:-}" ] && export PATH="$JAVA_HOME/bin:$PATH"
  if [ -x "$BT/apksigner" ] && command -v java >/dev/null; then
    if certs=$("$BT/apksigner" verify --print-certs "$APK" 2>&1); then
      pass "apk: apksigner verify OK"
      cert=$(printf '%s\n' "$certs" | sed -n 's/.*certificate SHA-256 digest: //p' | head -n1)
      echo "INFO apk: signer cert SHA-256 $cert"
      if [ -n "${BH_EXPECT_CERT:-}" ]; then
        if [ "$cert" = "$BH_EXPECT_CERT" ]; then
          pass "apk: signer cert matches expected (update-install over existing build)"
        else
          fail_or_warn apk "apk: signer cert $cert != expected $BH_EXPECT_CERT (new key = phone must uninstall first)"
        fi
      fi
    else
      fail_or_warn apk "apk: apksigner verify failed: $certs"
    fi
  else
    skip "apk: apksigner/java not available, signature not checked"
  fi
  if [ -x "$BT/aapt2" ]; then
    badging=$("$BT/aapt2" dump badging "$APK" 2>/dev/null | head -n1)
    apk_vc=$(printf '%s' "$badging" | sed -n "s/.*versionCode='\([^']*\)'.*/\1/p")
    apk_vn=$(printf '%s' "$badging" | sed -n "s/.*versionName='\([^']*\)'.*/\1/p")
    if [ "$apk_vc" = "$VERSION_CODE" ] && [ "$apk_vn" = "$VERSION_NAME" ]; then
      pass "apk: internal versionCode=$apk_vc versionName=$apk_vn match AndroidManifest"
    else
      fail_or_warn apk "apk: internal versionCode=$apk_vc versionName=$apk_vn != AndroidManifest $VERSION_CODE/$VERSION_NAME (APK predates manifest edit)"
    fi
  else
    skip "apk: aapt2 not available, internal version not checked"
  fi
  if [ -x "$BT/zipalign" ]; then
    if "$BT/zipalign" -c -p 4 "$APK" >/dev/null 2>&1; then
      pass "apk: zipalign -c -p 4 OK (stored .so page-aligned)"
    else
      fail_or_warn apk "apk: zipalign -c -p 4 failed (stored .so not page-aligned)"
    fi
  else
    skip "apk: zipalign not available, alignment not checked"
  fi
fi

# ---- Linux / Windows binaries ------------------------------------
check_bin() { # name dist-path target-path magic-hex
  if [ ! -f "$2" ]; then
    if required "$1"; then fail "$1: $2 missing"; else skip "$1: $2 missing"; fi
    return
  fi
  digest=$(sha256sum "$2" | cut -d' ' -f1)
  echo "INFO $1: $2 $(stat -c%s "$2") bytes sha256=$digest"
  magic=$(head -c 4 "$2" | od -An -tx1 | tr -d ' \n')
  case "$magic" in
    "$4"*) pass "$1: magic $magic OK" ;;
    *)     fail_or_warn "$1" "$1: magic $magic, want $4... (wrong/corrupt file?)" ;;
  esac
  if contains_version "$2"; then
    pass "$1: contains version string $CARGO_VERSION"
  else
    fail_or_warn "$1" "$1: does not contain version string $CARGO_VERSION (stale binary?)"
  fi
  if [ -f "$3" ]; then
    tdigest=$(sha256sum "$3" | cut -d' ' -f1)
    if [ "$tdigest" = "$digest" ]; then
      pass "$1: sha256 matches $3"
    else
      fail_or_warn "$1" "$1: sha256 $(printf '%.16s' "$digest")... != $3 $(printf '%.16s' "$tdigest")... (dist copy is not the just-built binary)"
    fi
  else
    skip "$1: $3 not present, hash comparison skipped"
  fi
}
check_bin linux dist/bedrock-horizon-linux-x86_64 target/release/bedrock-horizon 7f454c46
check_bin windows dist/bedrock-horizon.exe target/x86_64-pc-windows-gnu/release/bedrock-horizon.exe 4d5a

# ---- Helix payload / vanilla bundle -------------------------------
# Presence/integrity is checked and named either way:
# absent-and-not-required is an explicit WARN, never a silent SKIP
# or a fake PASS. Partial/corrupt/unrequested payloads are broken
# regardless of the opt-in flags (FAIL in apk scope, else WARN).
BH_INCLUDE_HELIX="${BH_INCLUDE_HELIX:-0}"
case "$BH_INCLUDE_HELIX" in
  0|1) ;;
  *) fail "helix: BH_INCLUDE_HELIX='$BH_INCLUDE_HELIX' must be 0 or 1"; BH_INCLUDE_HELIX=0 ;;
esac
if [ -f "$APK" ]; then
  HELIX_STRICT=0; in_scope apk && HELIX_STRICT=1
  python3 - "$APK" "$BH_INCLUDE_HELIX" "$HELIX_STRICT" <<'PY'
import hashlib, json, re, struct, sys, zipfile
apk = sys.argv[1]
include = sys.argv[2] == "1"
strict = sys.argv[3] == "1"  # apk in scope: problems FAIL, else WARN
data = ["block_palette.nbt", "block_types.json", "block_light.json",
        "block_translucency.json", "biomes.json"]
licenses = ["engine-LICENSE", "engine-NOTICE.md",
            "engine-ADDITIONAL-PERMISSIONS.md", "entity-LICENSE",
            "entity-NOTICE.md", "entity-ADDITIONAL-PERMISSIONS.md"]
sidecar = "lib/arm64-v8a/libvelors_engine.so"
manifest = "assets/velors/payload-manifest.txt"
expected = [sidecar, manifest]
expected += [f"assets/velors/data/{f}" for f in data]
expected += [f"assets/velors/licenses/{f}" for f in licenses]
problems = []
def bad(msg):
    problems.append(msg)
try:
    z = zipfile.ZipFile(apk)
except Exception as e:
    bad(f"helix: cannot open {apk} as zip to check Helix payload: {e}")
    z = None
if z is not None:
    all_names = z.namelist()
    names = set(all_names)
    dupes = sorted({n for n in all_names if all_names.count(n) > 1})
    if dupes:
        bad(f"assets: duplicate APK entries {dupes} (stale entry "
            f"shadowing the fresh one; rebuild, do not ship)")
    # build-apk.sh packages no assets other than assets/helix/**;
    # anything else is a stale leak, and fetch-at-install bundle
    # data / the Mojang server jar must never be redistributed
    # inside the APK at any path.
    unexpected = sorted(n for n in names
                        if n.startswith("assets/")
                        and not n.endswith("/")
                        and n not in expected)
    if unexpected:
        bad(f"assets: unexpected APK asset entries {unexpected} "
            f"(only the Helix payload may live under assets/)")
    bundled = sorted(n for n in names
                     if "worldgen-bundle/" in n
                     or n.endswith("bundle-manifest.json")
                     or re.search(r"(^|/)server-[^/]*\.jar$", n))
    if bundled:
        bad(f"bundle: vanilla bundle/server-jar entries inside "
            f"{apk}: {bundled} (fetch-at-install, local-only, "
            f"never redistributed)")
    present = [e for e in expected
               if e in names and z.getinfo(e).file_size > 0]
    missing = [e for e in expected if e not in present]
    if not present:
        if include:
            bad(f"helix: BH_INCLUDE_HELIX=1 but Helix payload "
                f"absent from {apk} (missing: {', '.join(missing)})")
        elif not problems:
            print(f"WARN helix: Helix payload absent from {apk} "
                  f"(BH_INCLUDE_HELIX=0, not required; bedrock "
                  f"generation falls back -- this is NOT a Helix pass)")
    else:
        if missing:
            bad(f"helix: partial Helix payload in {apk}, "
                f"missing/empty: {', '.join(missing)} "
                f"(present: {', '.join(present)}) -- rebuild, do not ship")
        if not include:
            bad(f"helix: Helix payload present in {apk} although "
                f"BH_INCLUDE_HELIX=0 (unrequested Mojang-derived "
                f"payload; set BH_INCLUDE_HELIX=1 to verify an APK "
                f"built with it, or rebuild without it)")
        if sidecar in present:
            if z.getinfo(sidecar).compress_type != zipfile.ZIP_STORED:
                bad(f"helix: {sidecar} in {apk} is not ZIP_STORED "
                    f"(Android cannot extract/exec it as packaged)")
            hdr = z.read(sidecar)[:20]
            if (len(hdr) != 20 or hdr[:4] != b"\x7fELF"
                    or hdr[4] != 2 or hdr[5] != 1):
                bad(f"helix: {sidecar} is not a 64-bit little-endian ELF")
            else:
                e_type, e_machine = struct.unpack_from("<HH", hdr, 16)
                if e_type != 3 or e_machine != 183:  # ET_DYN, AArch64
                    bad(f"helix: {sidecar} ELF type/machine "
                        f"{e_type}/{e_machine}, want PIE/AArch64 3/183")
        for f in data:
            entry = f"assets/velors/data/{f}"
            if entry in present and f.endswith(".json"):
                try:
                    parsed = json.loads(z.read(entry))
                    if not parsed:
                        bad(f"helix: {entry} is empty JSON")
                except Exception as e:
                    bad(f"helix: {entry} is not parseable JSON: {e}")
        if manifest in present and not missing:
            # payload-manifest.txt (build-apk.sh): helix_commit=<40hex>
            # plus sha256sum lines covering every other payload file.
            # Verify the APK bytes are exactly what was staged/pinned.
            text = z.read(manifest).decode("utf-8", "replace")
            commit = re.search(r"^helix_commit=([0-9a-f]{40})$",
                               text, re.M)
            if not commit:
                bad(f"helix: {manifest} has no helix_commit=<40-hex> "
                    f"pin line (unpinned Helix payload)")
            # Key by path, not digest: identical payload files
            # legitimately share one sha256.
            listed = {}
            for digest, path in re.findall(
                    r"^([0-9a-f]{64}) [ *](\S+)$", text, re.M):
                if path in listed:
                    bad(f"helix: {manifest} lists {path} twice")
                listed[path] = digest
            want = [e for e in expected if e != manifest]
            if sorted(listed) != sorted(want):
                bad(f"helix: {manifest} sha256 lines cover "
                    f"{sorted(listed)}, want exactly {sorted(want)}")
            else:
                for entry in want:
                    digest = hashlib.sha256(z.read(entry)).hexdigest()
                    if digest != listed[entry]:
                        bad(f"helix: {entry} sha256 {digest[:16]}... "
                            f"!= payload-manifest {listed[entry][:16]}..."
                            f" (stale/corrupt payload entry)")
        if include and not problems:
            print(f"PASS helix: Helix payload OK in {apk} "
                  f"(sidecar ZIP_STORED ELF PIE aarch64 + {len(data)} "
                  f"data + {len(licenses)} license files, "
                  f"payload-manifest hashes match APK bytes; "
                  f"runtime spawn not proven here)")
for msg in problems:
    if strict:
        print("FAIL", msg)
    else:
        print("WARN", msg, "(apk not --require'd; not failing)")
sys.exit(1 if problems and strict else 0)
PY
  [ $? -ne 0 ] && FAIL=1
elif [ "$BH_INCLUDE_HELIX" = 1 ]; then
  fail_or_warn apk "helix: BH_INCLUDE_HELIX=1 but $APK missing -- Helix payload presence cannot be verified"
else
  warn "helix: $APK missing -- Helix payload presence not verified (BH_INCLUDE_HELIX=0; this is NOT a Helix pass)"
fi

BH_REQUIRE_BUNDLE="${BH_REQUIRE_BUNDLE:-0}"
case "$BH_REQUIRE_BUNDLE" in
  0|1) ;;
  *) fail "bundle: BH_REQUIRE_BUNDLE='$BH_REQUIRE_BUNDLE' must be 0 or 1"; BH_REQUIRE_BUNDLE=0 ;;
esac
# Runtime resolution (src/bundle_fetch.rs, src/server.rs):
# $BH_WORLGEN_BUNDLE names the bundle dir itself, else
# <data_dir>/worldgen-bundle. $VELORS_BUNDLE_DIR is kept as a
# verify-only alias; the .local-bundle/ + worldgen-bundle/
# fallbacks are the dev-tree candidates.
BUNDLE_DIR="${BH_WORLGEN_BUNDLE:-${VELORS_BUNDLE_DIR:-}}"
if [ -z "$BUNDLE_DIR" ]; then
  if [ -d .local-bundle/worldgen-bundle ]; then
    BUNDLE_DIR=.local-bundle/worldgen-bundle
  elif [ -d worldgen-bundle ]; then
    BUNDLE_DIR=worldgen-bundle
  else
    BUNDLE_DIR=.local-bundle/worldgen-bundle
  fi
fi
if [ ! -d "$BUNDLE_DIR" ]; then
  if [ "$BH_REQUIRE_BUNDLE" = 1 ]; then
    fail "bundle: BH_REQUIRE_BUNDLE=1 but vanilla worldgen bundle absent at $BUNDLE_DIR (fetch-at-install, local-only; run scripts/bundle_fetch.py + conversion)"
  else
    warn "bundle: vanilla worldgen bundle absent at $BUNDLE_DIR (BH_REQUIRE_BUNDLE=0, not failing; fetch-at-install local-only -- this is NOT a bundle pass, bundle generation not verified)"
  fi
else
  python3 - "$BUNDLE_DIR" "$BH_REQUIRE_BUNDLE" <<'PY'
import hashlib, json, os, sys
bundle, require = sys.argv[1], sys.argv[2] == "1"
# Required loader files + partial-optional groups mirror
# scripts/bundle_manifest.py (derived from GeneratorData::load).
required = ["block_flags.json", "noises.json", "densities.json",
            "rules.json", "conditions.json", "settings.json",
            "carvers.json", "biomes.json", "biome_tags.json",
            "block_tags.json", "world_presets.json"]
groups = {
    "decoration (features+placed_features)":
        ("features.json", "placed_features.json"),
    "structure bundles (structures+sets+pools)":
        ("structures.json", "structure_sets.json",
         "template_pools.json"),
    "block behavior (blocks/ six files)":
        ("blocks/block-properties.nbt", "blocks/cached-collision.nbt",
         "blocks/cached-support.nbt", "blocks/survival-rules.json",
         "blocks/survival-extra-definitions.json",
         "blocks/placement-definitions.json"),
}
problems, found = [], {}
for dirpath, _dirs, files in os.walk(bundle):
    for name in files:
        full = os.path.join(dirpath, name)
        rel = os.path.relpath(full, bundle).replace(os.sep, "/")
        if rel.endswith(".part"):
            problems.append(f"stale partial file {rel} "
                            f"(interrupted fetch/conversion)")
            continue
        h = hashlib.sha256()
        with open(full, "rb") as fh:
            for chunk in iter(lambda: fh.read(1 << 20), b""):
                h.update(chunk)
        found[rel] = {"sha256": h.hexdigest(),
                      "size": os.path.getsize(full)}
for rel in required:
    if rel not in found or found[rel]["size"] == 0:
        problems.append(f"required loader file missing/empty: {rel}")
        continue
    try:
        with open(os.path.join(bundle, rel), encoding="utf-8") as fh:
            if not json.load(fh):
                problems.append(f"required loader file empty JSON: {rel}")
    except Exception as e:
        problems.append(f"required loader file unparseable: {rel}: {e}")
for group, members in groups.items():
    present = [m for m in members if m in found]
    if 0 < len(present) < len(members):
        problems.append(f"partial optional group {group}: "
                        f"present={present} (loader treats as absent)")
if "presets.json" not in found and not any(
        r.startswith("biome_parameters/") and r.endswith(".json")
        for r in found):
    problems.append("presets.json/biome_parameters/*.json absent "
                    "(preset biome sources hit MissingPreset)")
# Loader reads <bundle>/structure/** (data.rs dir.join("structure"));
# templates are NOT under structure/minecraft/ on disk.
templates = [r for r in found
             if r.startswith("structure/") and r.endswith(".nbt")]
if not templates:
    problems.append("structure/**/*.nbt templates absent "
                    "(templates resolve empty)")
manifest_rel = "bundle-manifest.json"
if manifest_rel not in found:
    problems.append("bundle-manifest.json absent (hashes/inventory "
                    "unproven; run scripts/bundle_manifest.py "
                    "--write after conversion, then --verify)")
else:
    try:
        with open(os.path.join(bundle, manifest_rel),
                  encoding="utf-8") as fh:
            recorded = json.load(fh).get("files", {})
        if not recorded:
            problems.append("bundle-manifest.json has no files map")
        for rel, info in sorted(recorded.items()):
            if rel not in found:
                problems.append(f"manifest file missing on disk: {rel}")
            elif found[rel]["sha256"] != info.get("sha256"):
                problems.append(f"hash mismatch vs manifest: {rel} "
                                f"(stale/hand-edited bundle file)")
            elif found[rel]["size"] != info.get("size"):
                problems.append(f"size mismatch vs manifest: {rel}")
        for rel in sorted(found):
            if rel != manifest_rel and rel not in recorded:
                problems.append(f"unlisted extra file: {rel} "
                                f"(not in bundle-manifest.json)")
    except Exception as e:
        problems.append(f"bundle-manifest.json unparseable: {e}")
if problems:
    for msg in problems:
        if require:
            print(f"FAIL bundle: {bundle}: {msg}")
        else:
            print(f"WARN bundle: {bundle}: {msg} "
                  f"(BH_REQUIRE_BUNDLE=0, not failing -- "
                  f"this is NOT a bundle pass)")
    sys.exit(1 if require else 0)
print(f"PASS bundle: vanilla worldgen bundle OK at {bundle} "
      f"({len(required)} required loader files parseable/non-empty, "
      f"{len(templates)} structure templates, manifest hashes match "
      f"{len(found) - 1} files; loader/runtime not proven here)")
PY
  [ $? -ne 0 ] && FAIL=1
fi

# ---- trap / stale artifacts ---------------------------------------
if [ -d dist ]; then
  for f in dist/PocketRust.* dist/bedrock-horizon-test*.apk dist/pocketrust-*; do
    [ -e "$f" ] && warn "trap artifact next to release files: $f (archive diagnostics under dist/diag/)"
  done
  # apksigner v4 sidecar: an .idsig older than its APK belongs to a
  # previous signing and must not be shipped/verified as current.
  if [ -f dist/bedrock-horizon.apk.idsig ] && [ -f "$APK" ] \
     && [ "$(stat -c%Y dist/bedrock-horizon.apk.idsig)" -lt "$(stat -c%Y "$APK")" ]; then
    warn "trap artifact: dist/bedrock-horizon.apk.idsig is older than $APK (stale signing sidecar; re-sign or remove)"
  fi
  # Newest real source (exclude nested target/ build dirs in crates/).
  # data/ + horizon-resources/ count: include_str!/include_bytes!
  # embed data/*.txt, data/*.b64 and horizon-resources/facts.json,
  # so an artifact older than them cannot contain current data.
  # Cargo.lock counts: a lockfile-only dependency change is still a
  # different binary. Same-second mtimes pass here; the target-hash
  # checks above are the exact gate when target/ exists.
  newest_src=$( { find src crates android scripts tools/helix-sidecar data horizon-resources -type f \( -name '*.rs' -o -name '*.java' -o -name '*.kt' -o -name '*.xml' -o -name '*.toml' -o -name '*.sh' -o -name '*.py' -o -name '*.go' -o -name 'go.mod' -o -name 'go.sum' -o -name '*.tsv' -o -name '*.md' -o -name '*.helix' -o -name '*.json' -o -name '*.nbt' -o -name '*.txt' -o -name '*.b64' -o -name '*.bin' -o -name '*.properties' \) -not -path '*/target/*' -not -path '*/.git/*' -printf '%T@ %p\n' 2>/dev/null; for f in Cargo.toml Cargo.lock build.rs; do [ -f "$f" ] && stat -c'%Y %n' "$f"; done; } | sort -n | tail -n1)
  newest_time="${newest_src%% *}"
  newest_file="${newest_src#* }"
  [ -n "$newest_src" ] && echo "INFO stale: newest source is $newest_file"
  for pair in "apk dist/bedrock-horizon.apk" "windows dist/bedrock-horizon.exe" "linux dist/bedrock-horizon-linux-x86_64"; do
    set -- $pair
    [ -f "$2" ] || continue
    mtime=$(stat -c%Y "$2")
    if [ -n "$newest_src" ] && [ "$mtime" -lt "${newest_time%.*}" ]; then
      if required "$1"; then
        fail "$2 is older than the newest source ($newest_file) — rebuild before claiming it contains current source"
      else
        warn "$2 is older than the newest source ($newest_file) — rebuild before claiming it contains current source"
      fi
    else
      pass "$2 is newer than the newest source ($newest_file)"
    fi
  done
else
  skip "stale: dist/ missing, trap/stale artifact checks not run"
fi

if [ "$FAIL" -ne 0 ]; then
  echo "verify-dist: FAIL"
  exit 1
fi
echo "verify-dist: OK (version $CARGO_VERSION)"
