#!/bin/bash
# Cross-compile bedrock-horizon Windows .exe.
# Linker preference: gcc-mingw-w64-x86-64, else a generated zig-cc
# wrapper around tools/zig/zig (the old repo's dist/zig-cc.sh pointed
# at the old tree and does not exist here — regenerate it locally).
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT=$PWD
export PATH="$HOME/.cargo/bin:$PATH"
command -v cargo >/dev/null || { echo "ERROR missing: cargo (PATH=$PATH)" >&2; exit 1; }
if command -v x86_64-w64-mingw32-gcc >/dev/null; then
  export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
elif [ -x "$ROOT/tools/zig/zig" ]; then
  mkdir -p dist
  cat > dist/zig-cc.sh <<EOF
#!/bin/bash
args=()
for a in "\$@"; do
  case "\$a" in
    -Wl,--disable-auto-image-base|-Wl,--dynamicbase|-Wl,--high-entropy-va|-Wl,--nxcompat|-Wl,-Bstatic|-Wl,-Bdynamic|-lsynchronization|-lgcc|-lgcc_eh|-lmsvcrt|-lmingwex|-lmingw32|-l:libpthread.a|-Wl,--out-implib=*) ;;
    *) args+=("\$a") ;;
  esac
done
exec "$ROOT/tools/zig/zig" cc -target x86_64-windows-gnu -Wl,/force:multiple "\${args[@]}"
EOF
  cat > dist/x86_64-w64-mingw32-dlltool <<EOF
#!/bin/bash
exec "$ROOT/tools/zig/zig" dlltool "\$@"
EOF
  chmod +x dist/zig-cc.sh dist/x86_64-w64-mingw32-dlltool
  export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER="$ROOT/dist/zig-cc.sh"
  export PATH="$ROOT/dist:$PATH" # dlltool shim for zig
else
  echo "ERROR: no Windows linker — install gcc-mingw-w64-x86-64 or restore tools/zig/zig" >&2
  exit 1
fi
# One-slot gate: queue behind any build already running, cap -j2.
. scripts/build-slot.sh
bh_acquire_build_slot "build-windows"
cargo build -j"$BH_JOBS" --release --bin bedrock-horizon --target x86_64-pc-windows-gnu
mkdir -p dist
cp target/x86_64-pc-windows-gnu/release/bedrock-horizon.exe dist/bedrock-horizon.exe
cmp target/x86_64-pc-windows-gnu/release/bedrock-horizon.exe dist/bedrock-horizon.exe
ls -la dist/bedrock-horizon.exe
sha256sum dist/bedrock-horizon.exe
bash scripts/verify-dist.sh --require windows
