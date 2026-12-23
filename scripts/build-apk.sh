#!/bin/bash
# Build velors Android APK (arm64-v8a) without Gradle:
# cargo cdylib -> javac -> d8 -> aapt2 link -> zipalign -> apksigner (debug key)
# Optional Bedrock payload: BH_INCLUDE_BEDROCK=1 also cross-compiles the
# Go sidecar as lib/arm64-v8a/libvelors_engine.so and packages its
# registry data + Bedrock license files under assets/velors/. Packaging
# alone does not wire Android runtime spawn/data extraction; see the
# warnings printed by this script and tools/bedrock-sidecar/README.md.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT=$PWD
# Local layout by default (tools/jdk + tools/android-sdk); CI overrides
# JAVA_HOME / ANDROID_SDK_ROOT / ANDROID_NDK_HOME.
export JAVA_HOME="${JAVA_HOME:-$ROOT/tools/jdk}"
export PATH="$HOME/.cargo/bin:$JAVA_HOME/bin:$PATH"
SDK="${ANDROID_SDK_ROOT:-${ANDROID_HOME:-$ROOT/tools/android-sdk}}"
NDK="${ANDROID_NDK_HOME:-$SDK/ndk}"
BT="$SDK/build-tools/34.0.0"
export ANDROID_NDK_HOME="$NDK"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android34-clang"
export CC_aarch64_linux_android="$CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER"
export AR_aarch64_linux_android="$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-ar"

# Bedrock is opt-in, never silently bundled: its registry data is
# Mojang-derived (see tools/bedrock-sidecar/NOTICE.bedrock.md), so putting
# it in an APK is an explicit distribution decision. Default 0 keeps
# the historical APK contents and the loud java-generator fallback.
BH_INCLUDE_BEDROCK="${BH_INCLUDE_BEDROCK:-0}"
export BH_INCLUDE_BEDROCK
case "$BH_INCLUDE_BEDROCK" in
  0|1) ;;
  *) echo "ERROR BH_INCLUDE_BEDROCK must be 0 or 1 (got: $BH_INCLUDE_BEDROCK)" >&2; exit 1 ;;
esac
BEDROCK_PINNED_COMMIT="995e1f2cec685921d338e57bfd71684ae37ca4b1"
BEDROCK_SIDECAR_DIR="$ROOT/tools/bedrock-sidecar"
BEDROCK_DATA_SRC="$BEDROCK_SIDECAR_DIR/.bedrock/worldgen/overworld/testdata"
BEDROCK_DATA_FILES=(block_palette.nbt block_types.json block_light.json block_translucency.json biomes.json)
BEDROCK_LICENSE_FILES=(LICENSE.bedrock NOTICE.bedrock.md ADDITIONAL-PERMISSIONS.bedrock.md)
GO_BIN="${GO_BIN:-}"

# Preflight: fail with the missing piece named, not a cryptic tool error.
missing=0
for p in "$JAVA_HOME/bin/javac" "$JAVA_HOME/bin/keytool" \
         "$SDK/platforms/android-34/android.jar" \
         "$BT/d8" "$BT/aapt2" "$BT/zipalign" "$BT/apksigner" \
         "$CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER" \
         "$AR_aarch64_linux_android"; do
  [ -e "$p" ] || { echo "ERROR missing: $p" >&2; missing=1; }
done
command -v cargo >/dev/null || { echo "ERROR missing: cargo (PATH=$PATH)" >&2; missing=1; }
command -v python3 >/dev/null || { echo "ERROR missing: python3" >&2; missing=1; }
if [ "$BH_INCLUDE_BEDROCK" = 1 ]; then
  # Fail before cargo if the exact Bedrock payload cannot be built.
  if [ -n "$GO_BIN" ]; then
    # An explicit GO_BIN is authoritative: never silently fall back.
    if [ ! -x "$GO_BIN" ]; then
      GO_BIN="$(command -v "$GO_BIN" || true)"
    fi
  else
    GO_BIN="$(command -v go || true)"
    if [ -z "$GO_BIN" ] && [ -x "$ROOT/tools/go/bin/go" ]; then
      GO_BIN="$ROOT/tools/go/bin/go"
    fi
  fi
  if [ -z "$GO_BIN" ] || [ ! -x "$GO_BIN" ]; then
    echo "ERROR missing: Go for Bedrock sidecar (set GO_BIN or restore tools/go/bin/go)" >&2
    missing=1
  fi
  command -v git >/dev/null || { echo "ERROR missing: git (needed to verify pinned Bedrock checkout)" >&2; missing=1; }
  for p in "$BEDROCK_SIDECAR_DIR/go.mod" "$BEDROCK_SIDECAR_DIR/main.go"; do
    [ -s "$p" ] || { echo "ERROR missing: $p" >&2; missing=1; }
  done
  for f in "${BEDROCK_DATA_FILES[@]}"; do
    [ -s "$BEDROCK_DATA_SRC/$f" ] || { echo "ERROR missing Bedrock registry data: $BEDROCK_DATA_SRC/$f" >&2; missing=1; }
  done
  for f in "${BEDROCK_LICENSE_FILES[@]}"; do
    [ -s "$BEDROCK_SIDECAR_DIR/$f" ] || { echo "ERROR missing Bedrock license file: $BEDROCK_SIDECAR_DIR/$f" >&2; missing=1; }
  done
  grep -q 'android:extractNativeLibs="true"' android/AndroidManifest.xml || {
    echo 'ERROR android/AndroidManifest.xml must set android:extractNativeLibs="true" for libvelors_engine.so' >&2
    missing=1
  }
  bedrock_actual_commit="$(git -C "$BEDROCK_SIDECAR_DIR/.bedrock/worldgen" rev-parse HEAD 2>/dev/null || true)"
  if [ "$bedrock_actual_commit" != "$BEDROCK_PINNED_COMMIT" ]; then
    echo "ERROR Bedrock checkout commit ${bedrock_actual_commit:-unknown} != pinned $BEDROCK_PINNED_COMMIT" >&2
    echo "Run tools/bedrock-sidecar/install.sh or restore the pinned checkout; refusing to package a different Bedrock." >&2
    missing=1
  fi
fi
[ "$missing" -eq 0 ] || { echo "Set JAVA_HOME / ANDROID_SDK_ROOT / ANDROID_NDK_HOME or restore tools/." >&2; exit 1; }
if [ "$BH_INCLUDE_BEDROCK" = 1 ]; then
  echo "WARNING: BH_INCLUDE_BEDROCK=1 packages the Bedrock sidecar, Mojang-derived registry data, and Bedrock licenses into this APK."
  echo "WARNING: this script only prepares/packages that payload. It does not by itself prove Android runtime spawn or asset extraction."
else
  echo "WARNING: Bedrock payload NOT included (BH_INCLUDE_BEDROCK=0); bedrock generation will fall back to java until the payload ships and runtime wiring is proven."
fi

# One-slot gate: queue behind any build already running, cap -j2.
# Acquired after preflight so a missing-tool failure never queues.
. scripts/build-slot.sh
bh_acquire_build_slot "build-apk"
# Clean staging before any payload build: stale .class/classes.dex or
# a stale Bedrock payload from a previous build must never leak into a
# candidate APK (d8/zip steps glob whatever staging contains).
rm -rf dist/apk
mkdir -p dist/apk/lib/arm64-v8a dist/apk/classes
if [ "$BH_INCLUDE_BEDROCK" = 1 ]; then
  echo "== Bedrock sidecar GOOS=android GOARCH=arm64 -> libvelors_engine.so"
  mkdir -p dist/apk/assets/velors/data dist/apk/assets/velors/licenses
  # Exact Android form from tools/bedrock-sidecar/README.md: a CGO-free
  # PIE executable named lib*.so so Android extracts it as a real file
  # in nativeLibraryDir. GOTOOLCHAIN=auto lets an older local Go fetch
  # or reuse the go.mod toolchain instead of silently using the wrong one.
  (cd "$BEDROCK_SIDECAR_DIR" && CGO_ENABLED=0 GOOS=android GOARCH=arm64 GOTOOLCHAIN="${GOTOOLCHAIN:-auto}" \
    "$GO_BIN" build -trimpath -ldflags="-s -w" \
    -o "$ROOT/dist/apk/lib/arm64-v8a/libvelors_engine.so" .)
  chmod 755 dist/apk/lib/arm64-v8a/libvelors_engine.so
  echo "== Bedrock entity sidecar GOOS=android GOARCH=arm64 -> libvelors_mob.so"
  (cd "$ROOT/tools/bedrock-entity-sidecar" && CGO_ENABLED=0 GOOS=android GOARCH=arm64 GOTOOLCHAIN="${GOTOOLCHAIN:-auto}" \
    "$GO_BIN" build -trimpath -ldflags="-s -w" \
    -o "$ROOT/dist/apk/lib/arm64-v8a/libvelors_mob.so" .)
  chmod 755 dist/apk/lib/arm64-v8a/libvelors_mob.so
  python3 - <<'PY'
import struct
path = "dist/apk/lib/arm64-v8a/libvelors_engine.so"
with open(path, "rb") as f:
    hdr = f.read(20)
if len(hdr) != 20 or hdr[:4] != b"\x7fELF" or hdr[4] != 2 or hdr[5] != 1:
    raise SystemExit(f"ERROR {path} is not a 64-bit little-endian ELF")
e_type, e_machine = struct.unpack_from("<HH", hdr, 16)
if e_type != 3 or e_machine != 183:  # ET_DYN (PIE), EM_AARCH64
    raise SystemExit(f"ERROR {path} ELF type/machine {e_type}/{e_machine}, want PIE/AArch64 3/183")
print(f"Bedrock sidecar ELF OK: {path} (PIE, AArch64)")
PY
  for f in "${BEDROCK_DATA_FILES[@]}"; do
    cp "$BEDROCK_DATA_SRC/$f" "dist/apk/assets/velors/data/$f"
  done
  for f in "${BEDROCK_LICENSE_FILES[@]}"; do
    cp "$BEDROCK_SIDECAR_DIR/$f" "dist/apk/assets/velors/licenses/engine-$(echo $f | sed s/.bedrock//)"
    cp "$ROOT/tools/bedrock-entity-sidecar/$f" "dist/apk/assets/velors/licenses/entity-$(echo $f | sed s/.bedrock//)"
  done
  {
    echo "engine_commit=$BEDROCK_PINNED_COMMIT"
    echo "sidecar=lib/arm64-v8a/libvelors_engine.so"
    echo "data_dir_asset=assets/velors/data"
    echo "licenses_asset=assets/velors/licenses"
    (cd dist/apk && sha256sum lib/arm64-v8a/libvelors_engine.so assets/velors/data/* assets/velors/licenses/*)
  } > dist/apk/assets/velors/payload-manifest.txt
  ls -lh dist/apk/lib/arm64-v8a/libvelors_engine.so
  sha256sum dist/apk/lib/arm64-v8a/libvelors_engine.so
fi
echo "== cargo build aarch64-linux-android (release, -j$BH_JOBS)"
# Root-package lib cdylib: root build.rs applies here too, so the
# APK inherits --cfg velors_gameplay ON by default (the
# slot holder printed the mode above). BH_NO_VELORS_GAMEPLAY=1
# in the environment is the only opt-out; this script does not
# set or clear the cfg itself.
cargo rustc -j"$BH_JOBS" --release --lib --target aarch64-linux-android --crate-type cdylib
# lib crate name is still pocketrust (see Cargo.toml) -> libpocketrust.so
cp target/aarch64-linux-android/release/libpocketrust.so dist/apk/lib/arm64-v8a/
echo "== javac"
javac -encoding UTF-8 -source 17 -target 17 -cp "$SDK/platforms/android-34/android.jar" -d dist/apk/classes android/src/com/pocketrust/server/*.java
echo "== d8"
"$BT/d8" --lib "$SDK/platforms/android-34/android.jar" --output dist/apk dist/apk/classes/com/pocketrust/server/*.class
echo "== aapt2 link"
mkdir -p dist/apk/res-compiled
"$BT/aapt2" compile --dir android/res -o dist/apk/res-compiled/res.zip
"$BT/aapt2" link -o dist/apk/base.apk -I "$SDK/platforms/android-34/android.jar" \
  --manifest android/AndroidManifest.xml --min-sdk-version 26 --target-sdk-version 34 \
  dist/apk/res-compiled/res.zip
cd dist/apk
python3 - <<'PY'
import os, zipfile
with zipfile.ZipFile('base.apk','a') as z:
    z.write('classes.dex','classes.dex',zipfile.ZIP_DEFLATED)
    # Native libs MUST be stored uncompressed + page-aligned so Android
    # can mmap/extract them (compressed .so = UnsatisfiedLinkError crash;
    # compressed libvelors_engine.so would not extract as an executable).
    z.write('lib/arm64-v8a/libpocketrust.so','lib/arm64-v8a/libpocketrust.so',zipfile.ZIP_STORED)
    if os.environ.get('BH_INCLUDE_BEDROCK') == '1':
        z.write('lib/arm64-v8a/libvelors_engine.so','lib/arm64-v8a/libvelors_engine.so',zipfile.ZIP_STORED)
        z.write('lib/arm64-v8a/libvelors_mob.so','lib/arm64-v8a/libvelors_mob.so',zipfile.ZIP_STORED)
        for root, dirs, files in os.walk('assets/velors'):
            dirs.sort()
            for name in sorted(files):
                path = os.path.join(root, name)
                z.write(path, path, zipfile.ZIP_DEFLATED)
PY
cd "$ROOT"
echo "== zipalign + sign"
"$BT/zipalign" -f -p 4 dist/apk/base.apk dist/apk/aligned.apk
if [ ! -f dist/debug.keystore ]; then
  echo "WARNING: dist/debug.keystore missing — generating a NEW signing key." >&2
  echo "WARNING: an APK signed with a new key will NOT install over an" >&2
  echo "WARNING: existing velors/velors install (signature mismatch);" >&2
  echo "WARNING: the phone would need an uninstall first. Restore the old" >&2
  echo "WARNING: keystore if this candidate is meant as an update." >&2
  # Keystore alias kept as pocketrust: same signing cert = update installs.
  keytool -genkeypair -keystore dist/debug.keystore -storepass android -keypass android \
    -alias pocketrust -keyalg RSA -keysize 2048 -validity 10000 \
    -dname "CN=velors,O=EXBY,C=IR"
fi
"$BT/apksigner" sign --ks dist/debug.keystore --ks-pass pass:android --key-pass pass:android \
  --out dist/velors.apk dist/apk/aligned.apk
"$BT/apksigner" verify --print-certs dist/velors.apk | grep -i "SHA-256" || true
echo "APK OK: dist/velors.apk"
ls -la dist/velors.apk
sha256sum dist/velors.apk
if [ "$BH_INCLUDE_BEDROCK" = 1 ]; then
  # Prove the signed APK carries the exact staged Bedrock payload, with
  # the sidecar stored (extractable), before anyone calls it shipped.
  python3 - <<'PY'
import hashlib, zipfile
apk = "dist/velors.apk"
staging = "dist/apk"
data = ["block_palette.nbt", "block_types.json", "block_light.json",
        "block_translucency.json", "biomes.json"]
licenses = ["engine-LICENSE", "engine-NOTICE.md", "engine-ADDITIONAL-PERMISSIONS.md", "entity-LICENSE", "entity-NOTICE.md", "entity-ADDITIONAL-PERMISSIONS.md"]
expected = {"lib/arm64-v8a/libvelors_engine.so": True,
            "lib/arm64-v8a/libvelors_mob.so": True,
            "assets/velors/payload-manifest.txt": False}
expected.update({f"assets/velors/data/{f}": False for f in data})
expected.update({f"assets/velors/licenses/{f}": False for f in licenses})
with zipfile.ZipFile(apk) as z:
    infos = z.infolist()
    names = [i.filename for i in infos]
    dupes = sorted({n for n in names if names.count(n) > 1})
    if dupes:
        raise SystemExit(f"ERROR duplicate APK entries: {dupes}")
    by_name = {i.filename: i for i in infos}
    for entry, must_store in expected.items():
        info = by_name.get(entry)
        if info is None:
            raise SystemExit(f"ERROR APK missing Bedrock entry: {entry}")
        if must_store and info.compress_type != zipfile.ZIP_STORED:
            raise SystemExit(f"ERROR APK Bedrock sidecar not ZIP_STORED: {entry}")
        apk_digest = hashlib.sha256(z.read(entry)).hexdigest()
        with open(f"{staging}/{entry}", "rb") as f:
            staged_digest = hashlib.sha256(f.read()).hexdigest()
        if apk_digest != staged_digest:
            raise SystemExit(f"ERROR APK Bedrock entry hash mismatch: {entry}")
        print(f"Bedrock APK entry OK: {entry} {info.file_size} bytes sha256={apk_digest}")
PY
  echo "WARNING: Bedrock payload is packaged in this APK; Android spawn/data-extraction still needs runtime wiring + phone proof."
else
  echo "WARNING: this APK does NOT contain the Bedrock sidecar/data/licenses."
fi
# Prove the shipped .so is the just-built one (stored, hash-identical,
# right version) before anyone sends this APK anywhere.
bash scripts/verify-dist.sh --require apk
