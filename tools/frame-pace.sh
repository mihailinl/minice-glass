#!/usr/bin/env bash
# How evenly an app's frames reach the compositor, in a test session (never the live desktop).
#   tools/frame-pace.sh SESSION [HZ] -- CMD ARGS...     run CMD there with WAYLAND_DEBUG=1 for SECS, stop it by PID
#   tools/frame-pace.sh --log LOG [HZ]                  analyse a WAYLAND_DEBUG log written elsewhere
# Env: SECS (12), FROM / TO (seconds after the first buffer to analyse, default 4 / SECS-1), or SINCE / UNTIL
#      (epoch seconds, `date +%s.%N`: e.g. around a scroll driven by vinput), OUT (log path),
#      PRE (a command run in the session SECS_PRE seconds after the start, e.g. a vinput drag; one string).
# Prints: commits of the toplevel surface per second, interval median / p90 / p99 / max (ms), the time from a frame
# callback to the commit that answers it (the app's own work for a frame: update, view, draw, present), and with HZ the
# intervals in display periods ("1:812 2:3 3+:0": 812 frames one period after the last one, 3 that skipped one).
# A smooth animation is all 1s at the display's rate; a timer-driven one is a mix of 1s and 2s (or 4s and 5s).
set -euo pipefail
VPLASMA=${VPLASMA:-$HOME/dev/minice-desktop/tools/vplasma.sh}
SECS=${SECS:-12}
analyse() {
  local log=$1 hz=${2:-0}
  awk -v from="${FROM:-4}" -v to="${TO:-$((SECS - 1))}" -v hz="$hz" -v since="${SINCE:-0}" -v until="${UNTIL:-0}" '
    function us(s) { gsub(/[\[\]]/, "", s); split(s, a, ":"); return ((a[1] * 60 + a[2]) * 60 + a[3]) * 1e6 }
    /get_xdg_surface\(/ && !surf { match($0, /wl_surface#[0-9]+\)/); surf = substr($0, RSTART, RLENGTH - 1) }
    surf && !first && index($0, "-> " surf ".attach(wl_buffer#") {
      first = us($1)
      # SINCE/UNTIL (epoch seconds): an absolute window instead of FROM/TO (WAYLAND_DEBUG stamps are UTC time of day)
      if (since > 0) { from = ((since * 1e6) % 86400e6 - first) / 1e6; to = ((until * 1e6) % 86400e6 - first) / 1e6 }
    }
    # frame callbacks of the surface: from the frame callback to the next commit is the time the app takes for a frame
    surf && index($0, "-> " surf ".frame(new id wl_callback#") { match($0, /wl_callback#[0-9]+/); cb[substr($0, RSTART, RLENGTH)] = 1 }
    first && match($0, /wl_callback#[0-9]+\.done/) { id = substr($0, RSTART, RLENGTH - 5); if (id in cb) { done = us($1); delete cb[id] } }
    first && index($0, "-> " surf ".commit(") {
      t = us($1) - first
      if (t >= from * 1e6 && t <= to * 1e6) {
        if (last) iv[n++] = (t - last) / 1000
        last = t
        if (done) { lat[m++] = (us($1) - done) / 1000; done = 0 }
      }
      else if (t < from * 1e6) last = 0
    }
    END {
      if (n < 2) { print "frames: none (nothing moved)"; exit }
      asort(iv); s = 0; for (i = 1; i <= n; i++) s += iv[i]
      printf "frames: %.1f/s  interval median %.2f p90 %.2f p99 %.2f max %.2f ms", n / (to - from), iv[int(n / 2) + 1], iv[int(n * 0.9) + 1], iv[int(n * 0.99) + 1], iv[n]
      if (m > 1) { asort(lat); printf "  callback->commit median %.2f p99 %.2f ms", lat[int(m / 2) + 1], lat[int(m * 0.99) + 1] }
      if (hz > 0) {
        p = 1000 / hz
        for (i = 1; i <= n; i++) { k = int(iv[i] / p + 0.5); if (k < 1) k = 1; if (k > 5) k = 5; h[k]++ }
        printf "  periods(%.2f ms) 1:%d 2:%d 3:%d 4:%d 5+:%d", p, h[1], h[2], h[3], h[4], h[5]
      }
      printf "\n"
    }' "$log"
}
if [[ ${1:-} == --log ]]; then analyse "$2" "${3:-0}"; exit; fi
session=${1:?usage: frame-pace.sh SESSION [HZ] -- CMD...}; shift
hz=0; [[ ${1:-} != -- ]] && { hz=$1; shift; }
[[ ${1:-} == -- ]] && shift
out=${OUT:-${TMPDIR:-$HOME/buildfs/tmp}/frame-pace-$session.log}
pidf=$out.pid; rm -f "$pidf"
"$VPLASMA" exec "$session" -- bash -c 'echo $$ > "$0"; exec env WAYLAND_DEBUG=1 "$@"' "$pidf" "$@" >"$out" 2>&1 &
for _ in $(seq 50); do [[ -s $pidf ]] && break; sleep 0.1; done
pid=$(cat "$pidf")
trap 'kill "$pid" 2>/dev/null || true' EXIT
if [[ -n ${PRE:-} ]]; then sleep "${SECS_PRE:-2}"; eval "$PRE" >/dev/null 2>&1 || true; sleep $((SECS - ${SECS_PRE:-2})); else sleep "$SECS"; fi
kill "$pid" 2>/dev/null || true; trap - EXIT
analyse "$out" "$hz"
