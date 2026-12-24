#!/usr/bin/env bash
# The measurements with two machine services (perf.md 5). From the checkout's root, with the
# locked crates and node_modules there; nothing is installed and no network is used:
#   two.sh prepare              the page and the release binaries
#   two.sh linux [smoke]        a year's size, the two costs of joining, a day sent again (read)
#   two.sh page [smoke]         a day of one agent sent again (Chromium, to the screen)
# Results: .local/perf/two/<name>.*/ (raw JSON and summary.zh-CN.md); its path is printed first.
set -euo pipefail
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}" CARGO_NET_OFFLINE=true
export WORKRIVER_NEXT="$CARGO_TARGET_DIR/release/workriver-next" PERF_DIAGNOSTIC=1
unset WORKRIVER_TOKEN WORKRIVER_USER PERF_DATA PERF_BINARY TWO PERF_SMOKE
tests=crates/workriver/tests
out="$PWD/.local/perf/two"
mkdir -p "$out"
tmp=$(mktemp -d "${TMPDIR:-/tmp}/tw.XXXXXX")
mkdir "$tmp/h"
export HOME="$tmp/h" TMPDIR="$tmp" WORKRIVER_E2E_TMP="$tmp"
cleanup() {
    if pgrep -f "$tmp/" >/dev/null; then echo "Still running: $(pgrep -f "$tmp/" | tr '\n' ' '). Kept $tmp" >&2
    else rm -rf -- "$tmp"; fi
}
trap cleanup EXIT
ready() {
    while :; do
        if [[ $(uname -s) == Darwin ]]; then load=$(sysctl -n vm.loadavg | awk '{print $2}')
        else read -r load _ </proc/loadavg; fi
        [[ $load =~ ^[0-9]+([.][0-9]+)?$ ]]
        if awk -v l="$load" 'BEGIN { exit !(l<=40) }'; then break; fi
        sleep 15
    done
}
perf() {
    ready
    (cd frontend/web && TWO="$1" node_modules/.bin/playwright test -c perf/perf.config.ts --project=chromium two.perf) 2>&1 | tee "$tmp/result"
    grep -Eq "^ +$2 passed" "$tmp/result"
}
sample() {
    SAMPLE_DIR=$(mktemp -d "$out/$1.XXXXXX")
    export SAMPLE_DIR
    echo "$SAMPLE_DIR"
    echo "$(uname -srm)，$(getconf _NPROCESSORS_ONLN) 核，提交 $(git rev-parse HEAD 2>/dev/null || echo 未知)" >"$SAMPLE_DIR/where"
    if [[ ${2:-} == smoke ]]; then export PERF_SMOKE=1; touch "$SAMPLE_DIR/smoke"; elif [[ -n ${2:-} ]]; then exit 2; fi
    node "$tests/two.mjs" check >"$tmp/check" || { cat "$tmp/check"; exit 1; }
}
case "${1:-}" in
    prepare)
        ready
        (cd frontend/web && node_modules/.bin/tsc -b && node_modules/.bin/vite build)
        cargo build --offline --locked --release -p workriver --features dev --bin workriver-next
        cargo test --offline --locked --release -p workriver --test process --no-run ;;
    linux)
        sample linux "${2:-}"
        # One part failing leaves the others' results: each is judged on its own.
        failed=0
        if [[ -n ${PERF_SMOKE:-} ]]; then counts='20 100' AGENTS=2 ROWS=40000 COMMANDS=400 PROFILE=year/10
        else
            counts='20 1000 12000' AGENTS=20 ROWS=216000 COMMANDS=1440 PROFILE=year
            df -Pk "$tmp" . | awk 'NR>1 { print "free KiB:", $4; if ($4<20971520) exit 1 }'
        fi
        export AGENTS ROWS COMMANDS PROFILE
        perf size 1 || failed=1
        for n in $counts; do
            ready
            cargo test --offline --locked --release -p workriver --test process -- --joining "$n" | tee -a "$SAMPLE_DIR/joining.jsonl" || failed=1
        done
        perf service 2 || failed=1
        node "$tests/two.mjs" "$SAMPLE_DIR" || failed=1
        exit $failed ;;
    page)
        sample page "${2:-}"
        export AGENTS=1 ROWS=216000 COMMANDS=1440
        if [[ -n ${PERF_SMOKE:-} ]]; then COMMANDS=400; fi
        perf page 2
        node "$tests/two.mjs" "$SAMPLE_DIR" ;;
    *) sed -n '2,7p' "$0" >&2; exit 2 ;;
esac
