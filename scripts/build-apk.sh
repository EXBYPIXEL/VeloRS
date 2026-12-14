#!/bin/bash
# Build velors Android APK (arm64-v8a) without Gradle:
# cargo cdylib -> javac -> d8 -> aapt2 link -> zipalign -> apksigner (debug key)
set -e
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
echo "== cargo build aarch64-linux-android (release)"
cargo rustc --release --lib --target aarch64-linux-android --crate-type cdylib
mkdir -p dist/apk/lib/arm64-v8a dist/apk/classes
# lib crate name is still pocketrust (see Cargo.toml) -> libpocketrust.so
cp target/aarch64-linux-android/release/libpocketrust.so dist/apk/lib/arm64-v8a/
echo "== javac"
javac -encoding UTF-8 -source 17 -target 17 -cp "$SDK/platforms/android-34/android.jar" -d dist/apk/classes android/src/com/pocketrust/server/*.java
echo "== d8"
"$BT/d8" --lib "$SDK/platforms/android-34/android.jar" --output dist/apk dist/apk/classes/com/pocketrust/server/*.class
echo "== aapt2 link"
"$BT/aapt2" link -o dist/apk/base.apk -I "$SDK/platforms/android-34/android.jar" \
  --manifest android/AndroidManifest.xml --min-sdk-version 26 --target-sdk-version 34
cd dist/apk
python3 - <<'PY'
import zipfile
with zipfile.ZipFile('base.apk','a') as z:
    z.write('classes.dex','classes.dex',zipfile.ZIP_DEFLATED)
    # Native lib MUST be stored uncompressed + page-aligned so Android
    # can mmap/extract it (compressed .so = UnsatisfiedLinkError crash).
    z.write('lib/arm64-v8a/libpocketrust.so','lib/arm64-v8a/libpocketrust.so',zipfile.ZIP_STORED)
PY
cd "$ROOT"
echo "== zipalign + sign"
"$BT/zipalign" -f -p 4 dist/apk/base.apk dist/apk/aligned.apk
if [ ! -f dist/debug.keystore ]; then
  # Keystore alias kept as pocketrust: same signing cert = update installs.
  keytool -genkeypair -keystore dist/debug.keystore -storepass android -keypass android \
    -alias pocketrust -keyalg RSA -keysize 2048 -validity 10000 \
    -dname "CN=velors,O=EXBY,C=IR"
fi
"$BT/apksigner" sign --ks dist/debug.keystore --ks-pass pass:android --key-pass pass:android \
  --out dist/velors.apk dist/apk/aligned.apk
"$BT/apksigner" verify dist/velors.apk && echo "APK OK: dist/velors.apk"
ls -la dist/velors.apk
