#!/bin/bash
# verify-dist.sh — scripted artifact verification (B1/B2/B7 in
# docs/gaps-070/testing-builds.md). Run before every Telegram APK
# send and in CI after each build job.
#
# Checks (each prints PASS/FAIL; exit 1 if any FAIL):
#   version sync   Cargo.toml version == AndroidManifest
#                  versionName, versionCode present and > 0
#   APK            dist/velors.apk exists; lib/arm64-v8a/
#                  libpocketrust.so inside is ZIP_STORED
#                  (uncompressed, mmap-able), byte-identical
#                  (sha256) to target/aarch64-linux-android/
#                  release/libpocketrust.so when that exists
#                  (the 0.6.0 "repackaged old .so" trap), ELF
#                  aarch64, contains the Cargo version string;
#                  classes.dex + AndroidManifest.xml present
#   Linux/Windows  dist/velors-linux-x86_64 / dist/velors.exe
#                  contain the Cargo version string (checked
#                  only when the file exists, unless --require)
#   traps          warn about stale/diagnostic artifacts sitting
#                  next to the release files in dist/ (PocketRust.*,
#                  velors-test*.apk) and artifacts older than src/
#
# Usage: scripts/verify-dist.sh [--require apk|linux|windows|all]
# Without --require, missing artifacts are SKIP, not FAIL (so a
# linux-only CI job can run it); version-sync always runs.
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
APK=dist/velors.apk
if [ ! -f "$APK" ]; then
  if required apk; then fail "apk: $APK missing"; else skip "apk: $APK missing"; fi
else
  python3 - "$APK" "$CARGO_VERSION" <<'PY'
import hashlib, sys, zipfile
apk, version = sys.argv[1], sys.argv[2]
fail = 0
def ok(msg): print("PASS apk:", msg)
def bad(msg):
    global fail
    fail = 1
    print("FAIL apk:", msg)
try:
    z = zipfile.ZipFile(apk)
except Exception as e:
    bad(f"cannot open {apk} as zip: {e}")
    sys.exit(1)
names = z.namelist()
for entry in ("classes.dex", "AndroidManifest.xml"):
    if entry in names: ok(f"{entry} present")
    else: bad(f"{entry} missing")
so = "lib/arm64-v8a/libpocketrust.so"
if so not in names:
    bad(f"{so} missing (entries: {names})")
    sys.exit(1)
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
fi

# ---- Linux / Windows binaries ------------------------------------
check_bin() { # name path kind
  if [ ! -f "$2" ]; then
    if required "$1"; then fail "$1: $2 missing"; else skip "$1: $2 missing"; fi
    return
  fi
  echo "INFO $1: $2 $(stat -c%s "$2") bytes sha256=$(sha256sum "$2" | cut -d' ' -f1)"
  if contains_version "$2"; then
    pass "$1: contains version string $CARGO_VERSION"
  else
    fail "$1: does not contain version string $CARGO_VERSION (stale binary?)"
  fi
}
check_bin linux dist/velors-linux-x86_64
check_bin windows dist/velors.exe

# ---- trap / stale artifacts (warnings, not failures) -------------
if [ -d dist ]; then
  for f in dist/PocketRust.* dist/velors-test*.apk dist/pocketrust-*; do
    [ -e "$f" ] && warn "trap artifact next to release files: $f (archive diagnostics under dist/diag/)"
  done
  newest_src=$(find src -name '*.rs' -printf '%T@\n' 2>/dev/null | sort -n | tail -n1)
  for f in dist/velors.apk dist/velors.exe dist/velors-linux-x86_64; do
    [ -f "$f" ] || continue
    mtime=$(stat -c%Y "$f")
    if [ -n "$newest_src" ] && [ "$mtime" -lt "${newest_src%.*}" ]; then
      warn "$f is older than the newest src/*.rs — rebuild before claiming it contains current source"
    fi
  done
fi

if [ "$FAIL" -ne 0 ]; then
  echo "verify-dist: FAIL"
  exit 1
fi
echo "verify-dist: OK (version $CARGO_VERSION)"
