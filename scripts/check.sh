#!/usr/bin/env bash
# The gate behind `just check`: fmt, clippy, tests. Quiet on success (one summary
# line per step); on failure prints the failing step's full output and exits 1.
# `just check-verbose` (or CHECK_VERBOSE=1) shows everything.
set -uo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

step() { # name, command...
    local name=$1 out rc t0=$SECONDS
    shift
    if [[ -n ${CHECK_VERBOSE:-} ]]; then
        echo "== $name"
        "$@"
        return
    fi
    out=$("$@" 2>&1)
    rc=$?
    if ((rc != 0)); then
        echo "$out"
        echo "check: $name FAILED" >&2
        exit 1
    fi
    case $name in
    test)
        local passed ignored
        passed=$(echo "$out" | awk '/^test result:/ {s += $4} END {print s+0}')
        ignored=$(echo "$out" | awk '/^test result:/ {s += $8} END {print s+0}')
        echo "check: test ok ($passed passed, $ignored ignored, $((SECONDS - t0))s)"
        ;;
    *) echo "check: $name ok ($((SECONDS - t0))s)" ;;
    esac
}

step fmt cargo fmt --all -- --check
step clippy cargo clippy --workspace --all-targets -- -D warnings
step test cargo test --workspace
echo "check: all green"
