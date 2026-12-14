#!/bin/bash
# Build velors Linux binary (release).
set -e
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
cargo build --release --bin velors
mkdir -p dist
cp target/release/velors dist/velors-linux-x86_64
ls -la dist/velors-linux-x86_64
