#!/usr/bin/env bash
# From the checkout root on the offline machine. See docs/design/next/perf.md sections 5.1 and 5.2.
set -euo pipefail
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}" CARGO_NET_OFFLINE=true
export WORKRIVER_NEXT="$CARGO_TARGET_DIR/release/workriver-next" PERF_DIAGNOSTIC=1
tmp=$(mktemp -d "${TMPDIR:-/tmp}/ac.XXXXXX")
mkdir "$tmp/h"
export HOME="$tmp/h" TMPDIR="$tmp" WORKRIVER_E2E_TMP="$tmp"
unset WORKRIVER_TOKEN WORKRIVER_USER PERF_DATA PERF_BINARY COPY APPROVAL SAMPLE_WRITES
out="$PWD/.local/perf/approvals"
mkdir -p "$out"
cleanup() {
    # Interrupted workers may have left development hosts watching their end file.
    for data in "$tmp"/{ap,cp,wr}-*/data; do
        if [[ -d $data ]]; then
            touch "$data/end"
            echo 'Interrupted sample: kept the temporary directory for inspection' >&2
            return
        fi
    done
    rm -rf -- "$tmp"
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
browser() {
    ready
    if [[ ${PLAYWRIGHT_BROWSERS_PATH:-} != /* ]] || ! (cd frontend/web && node -e "
        require('@playwright/test').chromium.launch({headless:true}).then(b=>b.close()).catch(()=>process.exit(1))
    ") >/dev/null 2>&1; then
        echo 'Chromium unavailable. Set PLAYWRIGHT_BROWSERS_PATH to the prepared browser directory and check its dependencies.' >&2
        exit 1
    fi
}
run() {
    ready
    local status=0 left
    (cd frontend/web && node_modules/.bin/playwright test -c perf/perf.config.ts --project=chromium "$@") 2>&1 | tee "$tmp/result" || status=$?
    # The executable can be shared by other jobs. Only this run owns this data path.
    if left=$(pgrep -f "$tmp/"); then
        echo "Round processes still running (pids): $left" | tee -a "$tmp/result" >&2
        return 1
    else
        [[ $? == 1 ]] || return 1
    fi
    [[ $status == 0 ]] && grep -Eq '  [1-9][0-9]* passed' "$tmp/result"
}
binary() {
    export PERF_BINARY
    PERF_BINARY=$(cat "$out/process")
    test -x "$PERF_BINARY" && test -x "$WORKRIVER_NEXT"
}
case "${1:-}" in
    traffic)
        browser
        unset PERF_SMOKE
        case "${2:-}" in
            smoke) export PERF_SMOKE=1 AGENTS=6 ROWS=72000 COMMANDS=480 ;;
            full) export AGENTS=20 ROWS=324000 COMMANDS=2160 ;;
            *) exit 2 ;;
        esac
        export SAMPLE_DIR
        SAMPLE_DIR=$(mktemp -d "$out/traffic-$2.XXXXXX")
        echo "$SAMPLE_DIR"
        AGENTS=0 COPY=calibrate run copy.perf -g 'calibrate commits'
        tail -1 .local/perf/report.jsonl > "$SAMPLE_DIR/calibration.json"
        SECONDS=0
        binary
        COPY=resend run copy.perf -g 'one more command' || { cp "$tmp/result" "$SAMPLE_DIR/failure.txt"; exit 1; }
        echo "$SECONDS" > "$SAMPLE_DIR/wall-seconds"
        node crates/workriver/tests/resend-traffic.mjs "$SAMPLE_DIR" ;;
    resend)
        binary
        case "$2-$3-$4" in file-1-attachment) ROWS=0 COMMANDS=1;;
        *)
        case "${2:-}" in none) ROWS=0 COMMANDS=0;; smoke) ROWS=6000 COMMANDS=10;; hour) ROWS=9000 COMMANDS=60;; day) ROWS=216000 COMMANDS=1440;; *) exit 2;; esac
        case "${3:-}" in 1|20) ;; *) exit 2;; esac
        case "${4:-}" in mixed) ;; output) COMMANDS=0;; commands) ROWS=0;; *) exit 2;; esac ;;
        esac
        export ROWS COMMANDS AGENTS=$3 RESEND=$4 SAMPLE_DIR
        SAMPLE_DIR=$(mktemp -d "$out/resend-$2-$3-$4.XXXXXX")
        echo "$SAMPLE_DIR"
        SECONDS=0
        for i in 1 2 3; do
            run resend.perf || { cp "$tmp/result" "$SAMPLE_DIR/failure.txt"; exit 1; }
        done
        echo "$SECONDS" > "$SAMPLE_DIR/wall-seconds"
        node crates/workriver/tests/resend.mjs "$SAMPLE_DIR" ;;
    prepare)
        browser
        ready
        (cd frontend/web && node_modules/.bin/tsc -b && node_modules/.bin/vite build)
        ready
        cargo build --offline --locked --release -p workriver --features dev --bin workriver-next
        ready
        cargo test --offline --locked --release -p workriver --test process --no-run --message-format=json-render-diagnostics |
            node -e 'for (const line of require("fs").readFileSync(0,"utf8").trim().split("\n")) {
              const row=JSON.parse(line)
              if(row.target?.name==="process" && row.executable) console.log(row.executable)
            }' > "$out/process"
        binary ;;
    check)
        browser
        run approvalCheck.perf
        COPY=calibrate run copy.perf -g 'calibrate commits'
        tail -1 .local/perf/report.jsonl > "$out/calibration.json"
        binary
        for kind in tool file; do
            for case_name in 'the same approval' 'decline takes effect'; do
                APPROVAL=calibrate KIND=$kind AGENTS=1 ROWS=6000 COMMANDS=10 run approval.perf -g "$case_name"
            done
        done ;;
    writes)
        binary
        export SAMPLE_DIR
        SAMPLE_DIR=$(mktemp -d "$out/writes.XXXXXX")
        for g in 'control 0' 'empty 0' 'empty 1' 'control 1' 'ahead 0' 'ahead 1' 'offline 0' 'offline 1'; do
            read -r SAMPLE_WRITES ATTACH <<< "$g"
            export SAMPLE_WRITES ATTACH
            SAMPLES=201 run command.perf
        done ;;
    group|smoke)
        case "${2:-}" in output|mixed|continuous) ;; *) exit 2;; esac
        case "${3:-}" in 0|1|20) ;; *) exit 2;; esac
        case "${4:-}" in tool|file) ;; *) exit 2;; esac
        browser
        binary
        df -Pk "$tmp" . | awk 'NR>1 { print "free KiB:", $4; if ($4<20971520) exit 1 }'
        export APPROVAL=$2 AGENTS=$3 KIND=$4 ROWS=216000 COMMANDS=1440 SAMPLE_DIR
        rounds=3
        if [[ $1 == smoke ]]; then ROWS=6000 COMMANDS=10 rounds=1; fi
        SAMPLE_DIR=$(mktemp -d "$out/$1-$2-$3-$4.XXXXXX")
        echo "$SAMPLE_DIR"
        for record in calibration.json browser.sha256; do
            if [[ -f $out/$record ]]; then cp "$out/$record" "$SAMPLE_DIR/"; fi
        done
        SECONDS=0
        for ((i=1;i<=rounds;i++)); do
            if ! (set -e; run approval.perf); then
                cp "$tmp/result" "$SAMPLE_DIR/failure.txt"
                for pending in "$SAMPLE_DIR"/approval-*/pending.json; do
                    if [[ -f $pending && ! -e ${pending%/*}/failure.txt ]]; then
                        cp "$tmp/result" "${pending%/*}/failure.txt"
                    fi
                done
                node crates/workriver/tests/approval-report.mjs "$SAMPLE_DIR" "$rounds" || true
                exit 1
            fi
        done
        echo "$SECONDS" > "$SAMPLE_DIR/wall-seconds"
        node crates/workriver/tests/approval-report.mjs "$SAMPLE_DIR" "$rounds" ;;
    *) echo 'prepare | check | writes | resend SIZE AGENTS MODE | traffic smoke|full | group|smoke output|mixed|continuous 0|1|20 tool|file' >&2; exit 2 ;;
esac
