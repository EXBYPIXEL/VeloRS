#!/usr/bin/env bash
# Install-time build of the Helix entity sidecar (desktop).
# Helix entity is NOT vendored into velors: clone the pinned commit
# into ./.helix/entity (gitignored), build ./helix-entity-sidecar.
# Android: cross-compile GOOS=android GOARCH=arm64 CGO_ENABLED=0 to
# lib/arm64-v8a/libhelix_entity_sidecar.so in the APK (jniLibs),
# same as the worldgen sidecar.
set -euo pipefail
cd "$(dirname "$0")"
HELIX_REPO="${HELIX_ENTITY_REPO:-https://github.com/helix-bedrock/entity}"
HELIX_COMMIT="5f83976267405c907390f9ed82016c490d0f8d25"
DEST=".helix/entity"
if [ -L "$DEST" ]; then
    echo "install: $DEST is a symlink (dev setup), leaving it as is"
elif [ -d "$DEST/.git" ]; then
    echo "install: Helix entity checkout present"
else
    mkdir -p .helix
    git init -q "$DEST"
    git -C "$DEST" remote add origin "$HELIX_REPO"
    git -C "$DEST" fetch --depth 1 origin "$HELIX_COMMIT"
    git -C "$DEST" checkout -q --detach FETCH_HEAD
fi
for f in LICENSE NOTICE.md ADDITIONAL-PERMISSIONS.md; do
    if [ -f "$DEST/$f" ]; then
        case "$f" in
            LICENSE) cp "$DEST/$f" LICENSE.helix ;;
            NOTICE.md) cp "$DEST/$f" NOTICE.helix.md ;;
            ADDITIONAL-PERMISSIONS.md) cp "$DEST/$f" ADDITIONAL-PERMISSIONS.helix.md ;;
        esac
    fi
done
CGO_ENABLED=0 go build -trimpath -ldflags="-s -w" -o helix-entity-sidecar .
echo "install: built ./helix-entity-sidecar"
