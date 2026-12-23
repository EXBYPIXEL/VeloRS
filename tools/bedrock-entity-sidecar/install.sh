#!/usr/bin/env bash
# Install-time build of the Bedrock entity sidecar (desktop).
# Bedrock entity is NOT vendored into velors: clone the pinned commit
# into ./.bedrock/entity (gitignored), build ./bedrock-entity-sidecar.
# Android: cross-compile GOOS=android GOARCH=arm64 CGO_ENABLED=0 to
# lib/arm64-v8a/libbedrock_entity_sidecar.so in the APK (jniLibs),
# same as the worldgen sidecar.
set -euo pipefail
cd "$(dirname "$0")"
BEDROCK_REPO="${BEDROCK_ENTITY_REPO:-https://github.com/bedrock-bedrock/entity}"
BEDROCK_COMMIT="5f83976267405c907390f9ed82016c490d0f8d25"
DEST=".bedrock/entity"
if [ -L "$DEST" ]; then
    echo "install: $DEST is a symlink (dev setup), leaving it as is"
elif [ -d "$DEST/.git" ]; then
    echo "install: Bedrock entity checkout present"
else
    mkdir -p .bedrock
    git init -q "$DEST"
    git -C "$DEST" remote add origin "$BEDROCK_REPO"
    git -C "$DEST" fetch --depth 1 origin "$BEDROCK_COMMIT"
    git -C "$DEST" checkout -q --detach FETCH_HEAD
fi
for f in LICENSE NOTICE.md ADDITIONAL-PERMISSIONS.md; do
    if [ -f "$DEST/$f" ]; then
        case "$f" in
            LICENSE) cp "$DEST/$f" LICENSE.bedrock ;;
            NOTICE.md) cp "$DEST/$f" NOTICE.bedrock.md ;;
            ADDITIONAL-PERMISSIONS.md) cp "$DEST/$f" ADDITIONAL-PERMISSIONS.bedrock.md ;;
        esac
    fi
done
CGO_ENABLED=0 go build -trimpath -ldflags="-s -w" -o bedrock-entity-sidecar .
echo "install: built ./bedrock-entity-sidecar"
