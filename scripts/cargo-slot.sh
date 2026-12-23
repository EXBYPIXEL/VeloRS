#!/bin/bash
# cargo-slot.sh — run ANY cargo command under the one-slot -j2 gate.
#
#   scripts/cargo-slot.sh check -p horizon-items
#   scripts/cargo-slot.sh test --release
#   scripts/cargo-slot.sh build --release --bin bedrock-horizon
#
# This is the only sanctioned way to run cargo by hand / from an
# agent on this machine: it queues behind any build already holding
# the slot (scripts/build-slot.sh) instead of running in parallel,
# and caps parallelism at -j2. -j is injected after the subcommand
# for the subcommands that accept it. Passing -j/--jobs yourself
# (any form, even -j2) is REFUSED outright with exit 2 before the
# slot is acquired and before cargo starts: an explicit -j defeats
# both the BH_JOBS clamp and CARGO_BUILD_JOBS, so it is never
# warn-and-exec'd. Args after `--` belong to the test/run binary
# and are not scanned.
set -euo pipefail
cd "$(dirname "$0")/.."

if [ $# -eq 0 ]; then
  echo "usage: scripts/cargo-slot.sh <cargo-args…>   e.g. scripts/cargo-slot.sh check" >&2
  exit 2
fi
export PATH="$HOME/.cargo/bin:$PATH"
command -v cargo >/dev/null || { echo "ERROR missing: cargo (PATH=$PATH)" >&2; exit 1; }

# shellcheck source=scripts/build-slot.sh
. scripts/build-slot.sh
# Refuse explicit -j/--jobs BEFORE queueing for the flock, so a
# violating invocation fails fast and never starts cargo. Scans the
# whole argv (also catches `cargo +toolchain check -j8`), stopping
# at `--`.
bh_refuse_explicit_jobs "$@"
bh_acquire_build_slot "cargo $*"

sub="$1"; shift
case "$sub" in
  build|check|test|clippy|bench|run|rustc|doc)
    echo "+ cargo $sub -j$BH_JOBS $*"
    # exec: cargo inherits fd 9, so the flock is held for exactly
    # cargo's lifetime and released when it (and its rustc children)
    # exit.
    exec cargo "$sub" -j"$BH_JOBS" "$@"
    ;;
  *)
    echo "+ cargo $sub $*"
    exec cargo "$sub" "$@"
    ;;
esac
