# build-slot.sh — one-slot build gate (sourced, not executed).
#
# WHY: many agents share one small VM (1.5 CPU). Parallel cargo runs
# thrash it and compress each other's timing (heavy-packet stagger
# bug shape). Rule: exactly ONE build on this machine at a time,
# capped at -j2. Every build entry point sources this file and calls
# bh_acquire_build_slot before invoking cargo:
#   scripts/build-linux.sh / build-windows.sh / build-apk.sh
#   scripts/build-candidate.sh  (holds the slot for the whole
#                                sequence; children inherit it)
#   scripts/cargo-slot.sh       (generic wrapper for check/test/…)
# Raw `cargo …` outside these scripts bypasses the gate — don't.
#
# Knobs (env):
#   BH_JOBS       cargo parallelism, default 2, hard-capped at 2
#                 (BH_JOBS=1 allowed; >2 is clamped with a warning).
#                 An explicit -j/--jobs on the cargo command line
#                 is REFUSED outright (bh_refuse_explicit_jobs,
#                 exit 2, no cargo started): neither the BH_JOBS
#                 clamp nor CARGO_BUILD_JOBS overrides an explicit
#                 -j, so warn-and-exec would defeat the cap.
#   BH_BUILD_LOCK lock file, default /tmp/bedrock-horizon-build.lock
#                 (machine-global on purpose: separate checkouts /
#                 target dirs still share the same CPU)
#   BH_BUILD_WAIT seconds to queue for the slot, default 7200;
#                 0 = wait forever. On timeout exits 75
#                 (EX_TEMPFAIL) naming the current holder.
#   BH_NO_HORIZON_GAMEPLAY
#                 NOT a build-slot knob: read by root build.rs,
#                 which turns --cfg bedrock_horizon_gameplay ON
#                 by default in every build of the root package
#                 (lib/bin/tests/Android cdylib). Every script
#                 here builds that package with cargo, so Linux/
#                 Windows/APK/candidate all inherit the cfg
#                 from build.rs; scripts must not set or clear
#                 it themselves. BH_NO_HORIZON_GAMEPLAY=1 is the
#                 documented opt-out (bisect/fallback only) and
#                 passes through the environment untouched; the
#                 slot holder prints which mode is in effect.
#
# Re-entrancy: the holder exports BH_BUILD_SLOT_HELD=1; child build
# scripts see it and skip re-locking (a second flock on a fresh fd
# would deadlock against the parent). The flock itself lives on fd 9
# of the holding shell and is released automatically when that shell
# exits — including kill/crash, so a dead holder never wedges the
# queue. Holder identity (pid/label/start) is written next to the
# lock so waiters can say WHO they are waiting for.

# --- jobs cap: -j2, no exceptions -----------------------------------
BH_JOBS="${BH_JOBS:-2}"
case "$BH_JOBS" in
  ''|*[!0-9]*|0)
    echo "ERROR BH_JOBS='$BH_JOBS' is not a positive integer" >&2
    exit 2 ;;
esac
if [ "$BH_JOBS" -gt 2 ]; then
  echo "WARN BH_JOBS=$BH_JOBS clamped to 2 (one-slot -j2 rule)" >&2
  BH_JOBS=2
fi
export BH_JOBS
# Belt and braces: even a cargo invocation that forgets -j inherits
# the cap. Call sites still pass -j"$BH_JOBS" explicitly so the cap
# is visible in logs.
export CARGO_BUILD_JOBS="$BH_JOBS"

# Refuse any explicit jobs flag in a cargo argv, before the slot is
# acquired and before cargo starts. Covers -j, -j8, -j=8, -j 8,
# --jobs, --jobs=8, --jobs 8, boolean-combined -vj8/-qj8, and the
# same cap-defeat via --config build.jobs=… (both --config=… and
# --config <value> forms). Scanning stops at `--`: everything after
# it belongs to the test/run binary, not to cargo. Even a compliant
# explicit -j2 is refused — the wrapper injects -j"$BH_JOBS" itself,
# and one spelling of the cap means no ambiguity in logs.
bh_refuse_explicit_jobs() { # cargo-args…
  local a prev=""
  for a in "$@"; do
    case "$a" in
      --) return 0 ;;
    esac
    if [ "$prev" = "--config" ]; then
      case "$a" in
        *jobs*)
          echo "ERROR refusing explicit '$prev $a': one-slot rule caps cargo at -j$BH_JOBS; remove the jobs override and let scripts/cargo-slot.sh inject -j$BH_JOBS. No cargo run started." >&2
          exit 2 ;;
      esac
    fi
    case "$a" in
      -j*|--jobs|--jobs=*|-[qv]j*|-[qv][qv]j*|--config*jobs*)
        echo "ERROR refusing explicit '$a': one-slot rule caps cargo at -j$BH_JOBS; remove -j/--jobs and let scripts/cargo-slot.sh inject -j$BH_JOBS. No cargo run started." >&2
        exit 2 ;;
    esac
    prev="$a"
  done
  return 0
}

bh_acquire_build_slot() { # label
  local label="${1:-build}"
  if [ "${BH_BUILD_SLOT_HELD:-0}" = "1" ]; then
    echo "== build slot: inherited from parent (${BH_BUILD_SLOT_LABEL:-?}), -j$BH_JOBS"
    return 0
  fi
  # Report (never change) the Horizon gameplay cfg mode build.rs
  # will apply, mirroring its opt-out values exactly, so a build
  # log proves whether the default-ON cfg or the fallback was
  # built. Printed once by the slot holder; children inherit.
  case "$(printf '%s' "${BH_NO_HORIZON_GAMEPLAY:-}" | tr '[:upper:]' '[:lower:]')" in
    1|true|yes|on)
      echo "== horizon gameplay cfg: OFF (BH_NO_HORIZON_GAMEPLAY=${BH_NO_HORIZON_GAMEPLAY} opt-out; Bedrock fallback adapters, NOT the default build)" ;;
    *)
      echo "== horizon gameplay cfg: ON by default (build.rs; opt out with BH_NO_HORIZON_GAMEPLAY=1)" ;;
  esac
  local lock="${BH_BUILD_LOCK:-/tmp/bedrock-horizon-build.lock}"
  local wait_s="${BH_BUILD_WAIT:-7200}"
  case "$wait_s" in
    ''|*[!0-9]*)
      echo "ERROR BH_BUILD_WAIT='$wait_s' is not a non-negative integer" >&2
      exit 2 ;;
  esac
  command -v flock >/dev/null || {
    echo "ERROR missing: flock (util-linux) — cannot enforce one-slot builds" >&2
    exit 1
  }
  mkdir -p "$(dirname "$lock")"
  # fd 9 stays open in the calling shell for its whole lifetime;
  # closing it (shell exit) releases the flock.
  exec 9>>"$lock"
  local waited=0 announced=0
  while ! flock -n 9; do
    if [ "$announced" -eq 0 ]; then
      echo "== build slot busy — queueing ($label). Holder: $(cat "$lock.info" 2>/dev/null || echo unknown)"
      announced=1
    fi
    if [ "$wait_s" -ne 0 ] && [ "$waited" -ge "$wait_s" ]; then
      echo "ERROR build slot still held after ${wait_s}s by: $(cat "$lock.info" 2>/dev/null || echo unknown)" >&2
      echo "ERROR not starting a parallel build (one-slot rule). Retry later or raise BH_BUILD_WAIT." >&2
      exit 75
    fi
    sleep 2
    waited=$((waited + 2))
    # Progress heartbeat every 60s so a queued agent is visibly
    # waiting, not silently stuck.
    if [ $((waited % 60)) -eq 0 ]; then
      echo "== build slot: still queued ${waited}s ($label). Holder: $(cat "$lock.info" 2>/dev/null || echo unknown)"
    fi
  done
  export BH_BUILD_SLOT_HELD=1
  export BH_BUILD_SLOT_LABEL="$label"
  printf 'pid=%s label=%s started=%s host=%s\n' \
    "${BASHPID:-$$}" "$label" "$(date -Is 2>/dev/null || date)" "$(hostname 2>/dev/null || echo ?)" \
    > "$lock.info" 2>/dev/null || true
  if [ "$waited" -gt 0 ]; then
    echo "== build slot acquired ($label) after ${waited}s queue, -j$BH_JOBS, lock=$lock"
  else
    echo "== build slot acquired ($label), -j$BH_JOBS, lock=$lock"
  fi
}
