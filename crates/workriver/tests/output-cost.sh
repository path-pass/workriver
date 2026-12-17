#!/usr/bin/env bash
# Run from the checkout on the offline build machine, with ACCEPT_PAGE=1 at creation.
# Node runs just the HTTP cases of copy.perf.ts. They have no browser fixture.
set -euo pipefail
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}" CARGO_NET_OFFLINE=true
tmp=$(mktemp -d "${TMPDIR:-/tmp}/oc.XXXXXX")
trap 'rm -rf -- "$tmp"' EXIT
mkdir "$tmp/h"
export HOME="$tmp/h" TMPDIR="$tmp" WORKRIVER_E2E_TMP="$tmp"
export WORKRIVER_NEXT="$CARGO_TARGET_DIR/release/workriver-next" PERF_DIAGNOSTIC=1
ready() {
    df -Pk "$tmp" . | awk 'NR>1 { print "free KiB:", $4; if ($4<4194304) exit 1 }'
    while true; do
        if [[ $(uname -s) == Darwin ]]; then load=$(sysctl -n vm.loadavg | awk '{print $2}')
        else read -r load _ </proc/loadavg; fi
        [[ "$load" =~ ^[0-9]+([.][0-9]+)?$ ]]
        echo "one-minute load: $load"
        if awk -v l="$load" 'BEGIN { exit !(l<=40) }'; then break; fi
        sleep 15
    done
}
cost() {
    ready
    cargo test --offline --locked --release -p workriver --test process -- --output-cost "$1" "$2"
}
http() {
    ready
    (cd frontend/web
     COPY="$1" node_modules/.bin/playwright test -c perf/perf.config.ts copy.perf --project=chromium -g "$2" | tee "$tmp/result"
     grep -q '  1 passed' "$tmp/result")
}
measure() {
    ready
    cargo test --offline --locked --release -p workriver --features dev --lib "store::output::cost::$1" -- --ignored --nocapture --test-threads=1 | tee "$tmp/result"
    grep -q 'test result: ok. 1 passed' "$tmp/result"
}
unset OUTPUT_YEAR
case "${1:-}" in
    prepare)
        ready
        (cd frontend/web && node_modules/.bin/tsc -b && node_modules/.bin/vite build)
        ready
        cargo build --offline --locked --release -p workriver --features dev --bin workriver-next
        ready
        cargo test --offline --locked --release -p workriver --test process --no-run ;;
    memory)
        if [[ -n ${PERF_SMOKE:-} ]]; then cost 3 0; cost 3 800
        else for rows in 0 9000 216000; do cost 20 "$rows"; done; fi ;;
    directories)
        if [[ -n ${PERF_SMOKE:-} ]]; then cost 10 0
        else
            for n in 20 1000 12000; do
                for sample in empty ended; do
                    ready
                    cargo test --offline --locked --release -p workriver --test process -- --output-cost "$n" 0 "$sample"
                done
            done
        fi ;;
    disk) measure output_disk ;;
    pairs) measure output_commit_pairs ;;
    output)
        export PROFILE="${2:-small}"
        if [[ $PROFILE == year ]]; then
            # The disk check finishes the walk before the HTTP measurement.
            # Both use this directory in place. The outer run owns the deadline.
            ready
            export OUTPUT_YEAR="$tmp"
            "$WORKRIVER_NEXT" seed --data "$tmp/data" --profile year --seed 1 > "$tmp/seed.json"
            measure output_disk
        fi
        http output 'output read' ;;
    approval)
        export AGENTS="${2:?number behind}" KIND="${3:?tool or file}"
        http card 'request to whole read' ;;
    overlap)
        export AGENTS=20
        if [[ -n ${PERF_SMOKE:-} ]]; then export AGENTS=3 ROWS=64000; fi
        http overlap 'short message and close' ;;
    traffic) http traffic 'main writes' ;;
    *) echo 'prepare | memory | directories | disk | pairs | output small|year | approval N tool|file | overlap | traffic' >&2; exit 2 ;;
esac
