#!/usr/bin/env bash
# Monitors unplugged and plugged back while an app is busy, in a test session with two outputs (never the live
# desktop): `examples/monitor_watch` is stopped (SIGSTOP), an output is disabled and enabled again with kscreen-doctor
# (KWin removes its wl_output global and adds a new one), and the app resumes and reads the whole batch at once.
# Exit 0 = it survived every round without a panic and, after each round, named the monitor its window is really on
# (the logical size of the enabled output under the window's centre).
#   MINICE_VPLASMA_SECOND=1920x1080 ~/dev/minice-desktop/tools/vplasma.sh start outputs
#   tools/output-churn.sh outputs [ROUNDS]      Env: BIN (default: the debug build of the example)
# KWin sends `wl_surface.leave` before the client sees `global_remove` on its own registry, so on KWin upstream winit
# 0.30.13 passes this too; the dead-output paths it cannot reach are covered by the vendored winit's unit tests
# (vendor/README.md). This is the smoke test that output churn as a whole leaves the app alive and right.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
session=${1:?session}; rounds=${2:-3}
VPLASMA=${VPLASMA:-$HOME/dev/minice-desktop/tools/vplasma.sh}
VWINDOWS=${VWINDOWS:-$HOME/dev/minice-desktop/tools/vwindows.sh}
export TMPDIR=${TMPDIR:-$HOME/buildfs/tmp}
BIN=${BIN:-${CARGO_TARGET_DIR:-$here/../target}/debug/examples/monitor_watch}
[[ -x $BIN ]] || { echo "no $BIN: cargo build --example monitor_watch" >&2; exit 2; }
pidf=$TMPDIR/output-churn-$session.pid; log=$TMPDIR/output-churn-$session.log
kd() { "$VPLASMA" exec "$session" -- kscreen-doctor "$@" 2>&1 | sed 's/\x1b\[[0-9;]*m//g'; }
# enabled outputs as "name x y w h"
outputs() {
  kd -o | awk '/^Output:/ { name = $3; on = 0 } /^\tenabled/ { on = 1 }
    /Geometry:/ && on { split($2, p, ","); split($3, s, "x"); print name, p[1], p[2], s[1], s[2] }'
}
mapfile -t names < <(outputs | cut -d' ' -f1)
(( ${#names[@]} >= 2 )) || { echo "the session needs two outputs (MINICE_VPLASMA_SECOND=1920x1080 at start)" >&2; exit 2; }

rm -f "$pidf"
"$VPLASMA" exec "$session" -- bash -c 'echo $$ > "$0"; exec "$@"' "$pidf" "$BIN" >"$log" 2>&1 &
for _ in $(seq 50); do [[ -s $pidf ]] && break; sleep 0.1; done
pid=$(cat "$pidf")
trap 'kill "$pid" 2>/dev/null || true; for n in "${names[@]}"; do kd "output.$n.enable" >/dev/null; done' EXIT
sleep 3

check() {
  local round=$1 win cx cy want got
  if ! kill -0 "$pid" 2>/dev/null || grep -q panicked "$log"; then
    echo "FAIL round $round: $(grep -m1 -A1 panicked "$log" | tail -n 1)"; exit 1
  fi
  sleep 1.5
  win=$("$VWINDOWS" "$session" minice-glass-monitor-watch | head -n 1)
  read -r _ x y w h _ <<<"$win"
  cx=$((x + w / 2)); cy=$((y + h / 2))
  # kscreen-doctor keeps reporting the configured position of an output whose neighbour was just disabled (KWin moved
  # it to 0,0): with one output left, that one is the answer
  want=$(outputs | awk -v cx="$cx" -v cy="$cy" '{ n++; one = $4 "x" $5 }
    $2 <= cx && cx < $2 + $4 && $3 <= cy && cy < $3 + $5 && !hit { hit = $4 "x" $5 }
    END { print (n == 1 ? one : hit) }')
  got=$(grep '^monitor ' "$log" | tail -n 1 | cut -d' ' -f2)
  [[ $got == "$want" ]] || { echo "FAIL round $round: the app says monitor $got, its window is on a $want output"; exit 1; }
  echo "round $round: on $want"
}

check 0
for r in $(seq "$rounds"); do
  for n in "${names[@]}"; do
    kill -STOP "$pid"
    kd "output.$n.disable" >/dev/null; sleep 0.5
    kill -CONT "$pid"; check "$r ($n off)"
    kill -STOP "$pid"
    kd "output.$n.enable" >/dev/null; sleep 0.5
    kill -CONT "$pid"; check "$r ($n on)"
  done
done
echo "PASS $rounds rounds: no panic, the app named its window's monitor after every change"
