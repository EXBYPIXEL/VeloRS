#!/usr/bin/env bash
# Install-time build of the Helix worldgen sidecar (desktop).
#
# Helix is NOT vendored into velors. This script clones the pinned
# Helix worldgen commit into ./.helix/worldgen (gitignored), then
# builds ./helix-sidecar importing it as a library. The Helix
# checkout also carries the registry data files the sidecar reads
# at runtime (overworld/testdata), so keep ./.helix next to the
# binary or point HELIX_WORLDGEN_DIR at the checkout.
#
# Requirements: git, Go >= 1.26 (the pinned Helix go.mod asks for
# go 1.26; with GOTOOLCHAIN=auto an older Go downloads the newer
# toolchain itself), network access for the clone and for Helix's
# own module dependencies (helix-data, world).
#
# Android: see README.md ("Android / jniLibs"). Do not run this
# script for the APK build; cross-compile instead.
set -euo pipefail
cd "$(dirname "$0")"

HELIX_REPO="${HELIX_REPO:-https://github.com/helix-bedrock/worldgen}"
HELIX_COMMIT="995e1f2cec685921d338e57bfd71684ae37ca4b1"
DEST=".helix/worldgen"

if [ -L "$DEST" ]; then
    echo "install: $DEST is a symlink (dev setup), leaving it as is"
elif [ -d "$DEST/.git" ]; then
    current="$(git -C "$DEST" rev-parse HEAD)"
    if [ "$current" != "$HELIX_COMMIT" ]; then
        echo "install: updating Helix checkout $current -> $HELIX_COMMIT"
        git -C "$DEST" fetch --depth 1 origin "$HELIX_COMMIT"
        git -C "$DEST" checkout --detach "$HELIX_COMMIT"
    else
        echo "install: Helix already at pinned commit $HELIX_COMMIT"
    fi
else
    echo "install: cloning $HELIX_REPO @ $HELIX_COMMIT into $DEST"
    mkdir -p .helix
    git init -q "$DEST"
    git -C "$DEST" remote add origin "$HELIX_REPO"
    git -C "$DEST" fetch --depth 1 origin "$HELIX_COMMIT"
    git -C "$DEST" checkout -q --detach FETCH_HEAD
fi

# The sidecar must ship with Helix's license terms next to it.
for f in LICENSE NOTICE.md ADDITIONAL-PERMISSIONS.md; do
    if [ -f "$DEST/$f" ]; then
        case "$f" in
            LICENSE) cp "$DEST/$f" LICENSE.helix ;;
            NOTICE.md) cp "$DEST/$f" NOTICE.helix.md ;;
            ADDITIONAL-PERMISSIONS.md) cp "$DEST/$f" ADDITIONAL-PERMISSIONS.helix.md ;;
        esac
    fi
done

echo "install: building ./helix-sidecar"
# -trimpath: no build-machine paths in the binary.
# CGO_ENABLED=0: static binary, no libc surprises on user machines.
CGO_ENABLED=0 go build -trimpath -ldflags="-s -w" -o helix-sidecar .
echo "install: built ./helix-sidecar ($(du -h helix-sidecar | cut -f1))"
echo "install: smoke test: python3 test_ipc.py ./helix-sidecar 12345"
