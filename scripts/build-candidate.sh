#!/bin/bash
# build-candidate.sh — ONE command for a phone-test candidate:
#   scripts/build-candidate.sh [all|apk|linux|windows] [--dry-run]
#
# Builds the requested artifacts sequentially under the one-slot
# -j2 gate (scripts/build-slot.sh): the candidate holds the single
# machine-wide build slot for the whole sequence and the platform
# scripts inherit it, so no other agent's build can interleave.
# Then runs
# verify-dist.sh --require <target> with the signer cert pinned to
# the key the phone's existing install was signed with, and prints
# a size/sha256 summary. Exits non-zero if any build or check fails
# — a green run is the minimum bar before sending anything to a
# phone. It does NOT push, release, or send anywhere.
set -euo pipefail
cd "$(dirname "$0")/.."

TARGET=all
DRY_RUN=0
for arg in "$@"; do
  case "$arg" in
    all|apk|linux|windows) TARGET=$arg ;;
    --dry-run) DRY_RUN=1 ;;
    -h|--help) sed -n '2,11p' "$0"; exit 0 ;;
    *) echo "ERROR unknown argument: $arg (want all|apk|linux|windows [--dry-run])" >&2; exit 2 ;;
  esac
done

# Signer cert of the velors 0.7.2 APK already on the phone
# (dist/debug.keystore, alias pocketrust). A candidate signed with
# any other key cannot update-install over it.
export BH_EXPECT_CERT="${BH_EXPECT_CERT:-a3cb1337ce9ad7fd808e1e11da01eb530d103bccb90e87fcf6fa4c66f414d4e1}"

VERSION=$(sed -n 's/^version[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' Cargo.toml | head -n1)
echo "== bedrock-horizon candidate $VERSION (target: $TARGET)"

# Hold the one build slot for the entire candidate (all platforms +
# verify) so artifacts provably come from one uninterrupted source
# state. Child scripts inherit BH_BUILD_SLOT_HELD=1 and skip
# re-locking. A dry run builds nothing, so it never queues.
. scripts/build-slot.sh
if [ "$DRY_RUN" -eq 0 ]; then
  bh_acquire_build_slot "build-candidate $TARGET"
else
  echo "== dry-run: build slot not acquired (nothing will be built)"
fi

run() {
  echo "+ $*"
  [ "$DRY_RUN" -eq 1 ] || "$@"
}

case "$TARGET" in
  all)
    run bash scripts/build-linux.sh
    run bash scripts/build-windows.sh
    run bash scripts/build-apk.sh
    ;;
  apk)     run bash scripts/build-apk.sh ;;
  linux)   run bash scripts/build-linux.sh ;;
  windows) run bash scripts/build-windows.sh ;;
esac

run bash scripts/verify-dist.sh --require "$TARGET"

[ "$DRY_RUN" -eq 1 ] && echo "== existing dist/ contents (NOT a fresh candidate)" || echo "== candidate summary ($VERSION)"
for f in dist/bedrock-horizon.apk dist/bedrock-horizon-linux-x86_64 dist/bedrock-horizon.exe; do
  case "$TARGET:$f" in
    all:*|apk:*apk|linux:*linux*|windows:*exe) ;;
    *) continue ;;
  esac
  if [ -f "$f" ]; then
    printf '%s  %s bytes  sha256=%s\n' "$f" "$(stat -c%s "$f")" "$(sha256sum "$f" | cut -d' ' -f1)"
  else
    echo "$f  MISSING"
  fi
done
[ "$DRY_RUN" -eq 1 ] && echo "(dry-run: nothing was built)"
echo "== candidate OK — not pushed, not sent; phone test decides"
