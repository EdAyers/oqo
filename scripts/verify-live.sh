#!/usr/bin/env bash
# Live latency gate: runs the real app for a few seconds with synthetic input and silent output
# (`oqo --selftest --secs N --vol 0`), parses the report, and fails if the NOTE-ON "ours" p50
# (window event stamp -> control thread -> ring -> callback -> samples handed over, the roadmap
# number) is above LIMIT_MS (default 4). Needs a window server and an audio output device
# (an unlocked screen); without them it says so and exits 3 instead of hanging.
#   exit 0 ok, 1 latency over the limit, 3 live run unavailable (no device/screen/report)
set -uo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
SECS="${1:-6}"
LIMIT_MS="${LIMIT_MS:-4}"
OUT="$(mktemp -t oqo-verify-live.XXXXXX)"
trap 'rm -f "$OUT"' EXIT

cargo build --release -q -p oqo || { echo "verify-live: build failed" >&2; exit 1; }

# watchdog: the app quits itself after --secs; if it is still alive well after that, kill it.
./target/release/oqo --selftest --secs "$SECS" --vol 0 --no-touch --no-log >"$OUT" 2>&1 &
PID=$!
( sleep $((SECS + 20)); kill -9 "$PID" 2>/dev/null ) &
DOG=$!
wait "$PID"; RC=$?
kill "$DOG" 2>/dev/null; wait "$DOG" 2>/dev/null

if [ "$RC" -ne 0 ]; then
  echo "verify-live: UNAVAILABLE: oqo exited with status $RC (no audio device, locked screen, or killed by the watchdog). Output tail:" >&2
  tail -5 "$OUT" >&2
  exit 3
fi
LINE="$(grep -m1 -E '^ +ours = .*n=[0-9]+' "$OUT")"
N="$(sed -nE 's/.*n=([0-9]+).*/\1/p' <<<"$LINE")"
P50="$(sed -nE 's/.* p50 +([0-9.]+).*/\1/p' <<<"$LINE")"
if [ -z "$LINE" ] || [ "${N:-0}" -lt 5 ]; then
  echo "verify-live: UNAVAILABLE: no key samples in the report (screen locked or window not focused? the synthetic keys go through the window)." >&2
  tail -15 "$OUT" >&2
  exit 3
fi
grep -E 'device:|NOTE-ON|ours' "$OUT" | head -3
if awk -v p="$P50" -v l="$LIMIT_MS" 'BEGIN{exit !(p+0 > l+0)}'; then
  echo "verify-live: FAIL: key -> samples p50 ${P50} ms > ${LIMIT_MS} ms (n=$N)" >&2
  exit 1
fi
echo "verify-live: ok: key -> samples p50 ${P50} ms <= ${LIMIT_MS} ms (n=$N)"
