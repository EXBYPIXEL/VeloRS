#!/bin/bash
# Build bedrock-horizon Linux binary (release).
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
command -v cargo >/dev/null || { echo "ERROR missing: cargo (PATH=$PATH)" >&2; exit 1; }
# One-slot gate: queue behind any build already running, cap -j2.
. scripts/build-slot.sh
bh_acquire_build_slot "build-linux"
cargo build -j"$BH_JOBS" --release --bin bedrock-horizon
mkdir -p dist
cp target/release/bedrock-horizon dist/bedrock-horizon-linux-x86_64
# The dist copy must be byte-identical to the just-built binary.
cmp target/release/bedrock-horizon dist/bedrock-horizon-linux-x86_64
ls -la dist/bedrock-horizon-linux-x86_64
sha256sum dist/bedrock-horizon-linux-x86_64
bash scripts/verify-dist.sh --require linux
