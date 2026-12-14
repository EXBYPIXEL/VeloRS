#!/bin/bash
# Cross-compile velors Windows .exe (requires gcc-mingw-w64-x86-64)
set -e
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
if command -v x86_64-w64-mingw32-gcc >/dev/null; then
  export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
else
  # Local fallback: zig cc wrapper (tools/zig), as used for PocketRust.exe
  export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER="$PWD/dist/zig-cc.sh"
  export PATH="$PWD/dist:$PATH" # dlltool shim for zig
fi
cargo build --release --bin velors --target x86_64-pc-windows-gnu
mkdir -p dist
cp target/x86_64-pc-windows-gnu/release/velors.exe dist/velors.exe
ls -la dist/velors.exe
