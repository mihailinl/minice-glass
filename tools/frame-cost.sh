#!/usr/bin/env bash
# What an app costs while it animates (or idles), in a test session (never the live desktop): CPU of a core (all
# threads, utime+stime), the GPU time its own DRM clients used (fdinfo drm-engine-gfx, deduplicated by drm-client-id),
# RSS / PSS, VRAM (fdinfo drm-memory-vram / drm-resident-vram), the session's KWin's CPU (compositing the window:
# blur, shadow) and the whole GPU's busy %, all over SECS after WARM.
#   tools/frame-cost.sh SESSION -- CMD ARGS...        start CMD there, measure, stop it by PID
#   tools/frame-cost.sh SESSION --pid PID              measure a process already running in the session
# Env: WARM (5), SECS (10), PRE (a command run after WARM-2 s, e.g. a vinput click), FPS (frames a second from
# frame-pace.sh: also prints CPU and GPU ms per frame).
# Prints: cpu% gpu_ms/s rss pss vram | kwin cpu% | gpu busy% [| per frame: cpu ms, gpu ms]
set -euo pipefail
VPLASMA=${VPLASMA:-$HOME/dev/minice-desktop/tools/vplasma.sh}
WARM=${WARM:-5}; SECS=${SECS:-10}
session=${1:?usage: frame-cost.sh SESSION -- CMD... | --pid PID}; shift
own=0
if [[ ${1:-} == --pid ]]; then pid=$2
else
  [[ ${1:-} == -- ]] && shift
  pidf=${TMPDIR:-$HOME/buildfs/tmp}/frame-cost-$session.pid; rm -f "$pidf"
  "$VPLASMA" exec "$session" -- bash -c 'echo $$ > "$0"; exec "$@"' "$pidf" "$@" >"${pidf%.pid}.log" 2>&1 &
  for _ in $(seq 50); do [[ -s $pidf ]] && break; sleep 0.1; done
  pid=$(cat "$pidf"); own=1
  trap 'kill "$pid" 2>/dev/null || true' EXIT
fi
# the session's KWin: the kwin_wayland child of the dbus-run-session that carries the session's runtime dir (KWin
# itself has capabilities: its environ and fdinfo are closed, its stat is not)
kwin=$(pgrep -u "$(id -u)" -x dbus-run-sessio | while read -r p; do
  if grep -qz "^XDG_RUNTIME_DIR=/run/user/$(id -u)/minice-vplasma-$session\$" "/proc/$p/environ" 2>/dev/null; then pgrep -P "$p" -x kwin_wayland; fi
  done | head -1) || true
busy=$(ls /sys/class/drm/card*/device/gpu_busy_percent 2>/dev/null | head -1)
tck=$(getconf CLK_TCK)
ticks() { awk '{ print $14 + $15 }' "/proc/$1/stat"; }
# gfx engine ns of a process's DRM clients, each client once (several fds can share one client)
gpu_ns() { for f in /proc/"$1"/fdinfo/*; do awk '/^drm-client-id:/ { id = $2 } /^drm-engine-gfx:/ { g = $2 } END { if (id != "") print id, g + 0 }' "$f" 2>/dev/null; done | sort -u -k1,1 | awk '{ s += $2 } END { printf "%d", s }'; }
vram() { for f in /proc/"$1"/fdinfo/*; do awk '/^drm-client-id:/ { id = $2 } /^drm-(memory|resident)-vram:/ { v = $2; u = $3 } END { if (id != "") print id, (u == "MiB" ? v * 1024 : v) }' "$f" 2>/dev/null; done | sort -u -k1,1 | awk '{ s += $2 } END { printf "%.0f", s / 1024 }'; }
mem() { awk '/^Rss:/ { r = $2 } /^Pss:/ { p = $2 } END { printf "%.0f %.0f", r / 1024, p / 1024 }' "/proc/$1/smaps_rollup"; }
if [[ -n ${PRE:-} ]]; then sleep $((WARM > 2 ? WARM - 2 : 0)); eval "$PRE" >/dev/null 2>&1 || true; sleep 2; else sleep "$WARM"; fi
a=$(ticks "$pid"); g=$(gpu_ns "$pid"); ka=0
[[ -n $kwin ]] && ka=$(ticks "$kwin")
# the whole GPU's busy %, sampled 10 times a second (it includes the live desktop: compare runs, not absolutes)
gb=0; n=0
for _ in $(seq $((SECS * 10))); do [[ -n $busy ]] && gb=$((gb + $(cat "$busy"))); n=$((n + 1)); sleep 0.1; done
b=$(ticks "$pid"); h=$(gpu_ns "$pid"); m=$(mem "$pid"); v=$(vram "$pid"); kb=0
[[ -n $kwin ]] && kb=$(ticks "$kwin")
awk -v a="$a" -v b="$b" -v g="$g" -v h="$h" -v ka="$ka" -v kb="$kb" -v s="$SECS" -v t="$tck" \
  -v m="$m" -v v="$v" -v fps="${FPS:-0}" -v gb="$gb" -v n="$n" 'BEGIN {
  cpu = 100 * (b - a) / (s * t); gpu = (h - g) / 1e6 / s
  printf "cpu %.2f %%  gpu %.2f ms/s  rss/pss %s MiB  vram %s MiB  | kwin cpu %.2f %% | gpu busy %.1f %%", cpu, gpu, m, v, 100 * (kb - ka) / (s * t), gb / n
  if (fps > 0) printf "  | per frame: cpu %.2f ms gpu %.3f ms", cpu * 10 / fps, gpu / fps
  printf "\n" }'
if [[ $own == 1 ]]; then kill "$pid" 2>/dev/null || true; trap - EXIT; fi
