#!/usr/bin/env bash
# What a job of the suite took of its machine: `peak.sh start` samples in the background every
# five seconds, `peak.sh report` prints the peaks. Memory in use, without the cache of files.
set -euo pipefail
file=${RUNNER_TEMP:?}/peak.txt
used() { # MB in use, MB of swap
  if [[ $(uname) == Darwin ]]; then
    vm_stat | awk '/page size of/ {size = $8} /^(Anonymous pages|Pages wired down|Pages occupied by compressor):/ {n += $NF} END {printf "%d ", n * size / 1048576}'
    sysctl -n vm.swapusage | awk '{printf "%d\n", $6}'
  else
    awk '/^MemTotal/ {t = $2} /^MemAvailable/ {a = $2} /^SwapTotal/ {s = $2} /^SwapFree/ {f = $2} END {printf "%d %d\n", (t - a) / 1024, (s - f) / 1024}' /proc/meminfo
  fi
}
case ${1:-} in
  start) nohup "$0" sample >/dev/null 2>&1 </dev/null & ;;
  sample) while :; do used >>"$file"; sleep 5; done ;;
  report) awk '$1 > m {m = $1} $2 > s {s = $2} END {printf "peak memory: %d MB, swap: %d MB\n", m, s}' "$file" ;;
  *) echo "usage: $0 start|report" >&2; exit 2 ;;
esac
