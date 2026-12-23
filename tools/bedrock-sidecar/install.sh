#!/usr/bin/env bash
# Install-time build of the Bedrock worldgen sidecar (desktop).
#
# Bedrock is NOT vendored into velors. This script clones the pinned
# Bedrock worldgen commit into ./.bedrock/worldgen (gitignored), then
# builds ./bedrock-sidecar importing it as a library. The Bedrock
# checkout also carries the registry data files the sidecar reads
# at runtime (overworld/testdata), so keep ./.bedrock next to the
# binary or point BEDROCK_WORLDGEN_DIR at the checkout.
#
# Requirements: git, Go >= 1.26 (the pinned Bedrock go.mod asks for
# go 1.26; with GOTOOLCHAIN=auto an older Go downloads the newer
# toolchain itself), network access for the clone and for Bedrock's
# own module dependencies (bedrock-data, world).
#
# Android: see README.md ("Android / jniLibs"). Do not run this
# script for the APK build; cross-compile instead.
set -euo pipefail
cd "$(dirname "$0")"

BEDROCK_REPO="${BEDROCK_REPO:-https://github.com/bedrock-bedrock/worldgen}"
BEDROCK_COMMIT="995e1f2cec685921d338e57bfd71684ae37ca4b1"
DEST=".bedrock/worldgen"

if [ -L "$DEST" ]; then
    echo "install: $DEST is a symlink (dev setup), leaving it as is"
elif [ -d "$DEST/.git" ]; then
    current="$(git -C "$DEST" rev-parse HEAD)"
    if [ "$current" != "$BEDROCK_COMMIT" ]; then
        echo "install: updating Bedrock checkout $current -> $BEDROCK_COMMIT"
        git -C "$DEST" fetch --depth 1 origin "$BEDROCK_COMMIT"
        git -C "$DEST" checkout --detach "$BEDROCK_COMMIT"
    else
        echo "install: Bedrock already at pinned commit $BEDROCK_COMMIT"
    fi
else
    echo "install: cloning $BEDROCK_REPO @ $BEDROCK_COMMIT into $DEST"
    mkdir -p .bedrock
    git init -q "$DEST"
    git -C "$DEST" remote add origin "$BEDROCK_REPO"
    git -C "$DEST" fetch --depth 1 origin "$BEDROCK_COMMIT"
    git -C "$DEST" checkout -q --detach FETCH_HEAD
fi

# The sidecar must ship with Bedrock's license terms next to it.
for f in LICENSE NOTICE.md ADDITIONAL-PERMISSIONS.md; do
    if [ -f "$DEST/$f" ]; then
        case "$f" in
            LICENSE) cp "$DEST/$f" LICENSE.bedrock ;;
            NOTICE.md) cp "$DEST/$f" NOTICE.bedrock.md ;;
            ADDITIONAL-PERMISSIONS.md) cp "$DEST/$f" ADDITIONAL-PERMISSIONS.bedrock.md ;;
        esac
    fi
done

echo "install: building ./bedrock-sidecar"
# -trimpath: no build-machine paths in the binary.
# CGO_ENABLED=0: static binary, no libc surprises on user machines.
CGO_ENABLED=0 go build -trimpath -ldflags="-s -w" -o bedrock-sidecar .
echo "install: built ./bedrock-sidecar ($(du -h bedrock-sidecar | cut -f1))"
echo "install: smoke test: python3 test_ipc.py ./bedrock-sidecar 12345"
