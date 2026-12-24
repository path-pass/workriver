#!/usr/bin/env bash
# The measurements with two machine services (perf.md 5). From the checkout's root, with the
# locked crates and node_modules there; nothing is installed and no network is used:
#   two.sh prepare              the page and the release binaries
#   two.sh linux [smoke]        a year's size, the two costs of joining, a day sent again (read)
#   two.sh page [smoke]         a day of one agent sent again (Chromium, to the screen)
#   two.sh check                what makes a part count for nothing, each tried (also before a run)
# Results: .local/perf/two/<name>.*/ (raw JSON and summary.zh-CN.md); its path is printed first.
set -euo pipefail
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}" CARGO_NET_OFFLINE=true
export WORKRIVER_NEXT="$CARGO_TARGET_DIR/release/workriver-next" PERF_DIAGNOSTIC=1
# Nothing of another measurement's, nor of the caller's, is measured with.
unset WORKRIVER_TOKEN WORKRIVER_USER PERF_DATA PERF_BINARY PERF_SMOKE TWO PROFILE AGENTS ROWS COMMANDS \
    RESEND ATTACH APPROVAL COPY SAMPLES SAMPLE_DIR SAMPLE_PORT SAMPLE_WRITES
tests=crates/workriver/tests
out="$PWD/.local/perf/two"
failed=0
mkdir -p "$out"
tmp=$(mktemp -d "${TMPDIR:-/tmp}/tw.XXXXXX")
mkdir "$tmp/h"
export HOME="$tmp/h" TMPDIR="$tmp" WORKRIVER_E2E_TMP="$tmp"
# This run's own processes: each names a file under the directory only this run has.
ours() { pgrep -f "$tmp/"; }
# Tells them to end and waits; false when one is left.
finish() {
    local pid n
    for pid in $(ours); do
        if ps -o command= -p "$pid" | grep -qF "$tmp/"; then kill "$pid" || true; fi
    done
    for ((n = 0; n < 150; n++)); do ours >/dev/null || return 0; sleep 0.1; done
    return 1
}
cleanup() {
    local rc=$?
    trap - EXIT
    if ours >/dev/null; then
        rc=1 failed=1
        finish || echo "Still running: $(ours | tr '\n' ' ')" >&2
    fi
    if [[ $failed == 0 ]]; then rm -rf -- "$tmp"; else echo "Kept $tmp" >&2; fi
    exit "$rc"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
ready() {
    while :; do
        if [[ $(uname -s) == Darwin ]]; then load=$(sysctl -n vm.loadavg | awk '{print $2}')
        else read -r load _ </proc/loadavg; fi
        [[ $load =~ ^[0-9]+([.][0-9]+)?$ ]] || exit 1
        if awk -v l="$load" 'BEGIN { exit !(l<=40) }'; then break; fi
        sleep 15
    done
}
# part NAME PASSED FILES COMMAND...: counts only once its command ended well, with that many
# tests passed, its files written and nothing of it running. NAME.valid or NAME.failed says so:
# two.mjs reads that before any number. The other parts go on.
part() {
    local name=$1 passed=$2 files=$3 why='' f
    shift 3
    rm -f "$tmp/rc"
    ( rc=0; "$@" 2>&1 || rc=$?; echo "$rc" >"$tmp/rc" ) | tee "$SAMPLE_DIR/$name.log" || true
    [[ $(cat "$tmp/rc" 2>/dev/null) == 0 ]] || why="命令失败，退出码 $(cat "$tmp/rc" 2>/dev/null || echo 不明)"
    if [[ -z $why && $passed != 0 ]]; then grep -Eq "^ +$passed passed" "$SAMPLE_DIR/$name.log" || why="没有 $passed 个用例通过"; fi
    for f in $files; do [[ -n $why || -s $SAMPLE_DIR/$f ]] || why="缺 $f"; done
    if ours >/dev/null; then
        why="${why:+$why；}有进程没有结束"
        finish || why="$why，也停不下来"
    fi
    if [[ -z $why ]]; then touch "$SAMPLE_DIR/$name.valid"
    else echo "$why" | tee "$SAMPLE_DIR/$name.failed"; failed=1; fi
}
# The tests of one kind (two.perf.ts).
perf() { cd frontend/web && TWO=$1 node_modules/.bin/playwright test -c perf/perf.config.ts --project=chromium two.perf; }
joining() { cargo test --offline --locked --release -p workriver --test process -- --joining "$1" >"$SAMPLE_DIR/joining-$1.jsonl"; }
# Bash 3.2 (macOS) does not end at a `[[ ]]` that fails: this does.
must() { "$@" || { echo "two.sh check: not so: $*" >&2; exit 1; }; }
check() {
    SAMPLE_DIR="$tmp/check"
    local name
    export SAMPLE_DIR
    mkdir "$SAMPLE_DIR"
    echo page >"$SAMPLE_DIR/mode"
    refused() { # NAME WORDS COMMAND: the part fails for that reason, and the report says so.
        part "$1" 2 'control.json backlog.json' sh -c "$3" "$tmp/check"
        must grep -q "$2" "$SAMPLE_DIR/$1.failed"
        must test ! -e "$SAMPLE_DIR/$1.valid"
        rm "$SAMPLE_DIR"/*.json
    }
    local both='echo {} >"$SAMPLE_DIR/control.json"; echo {} >"$SAMPLE_DIR/backlog.json"'
    refused day '退出码 1' "$both; echo '  1 failed'; echo '  1 passed'; exit 1"
    if node "$tests/two.mjs" "$SAMPLE_DIR" >"$tmp/said"; then must false; fi
    must grep -q '整组无效：命令失败，退出码 1' "$tmp/said"
    refused printed '退出码 7' "$both; echo '  2 passed (1s)'; exit 7"
    refused fewer '没有 2 个用例通过' "$both; echo '  1 passed (1s)'"
    refused missing '缺 backlog.json' "$both; rm \"\$SAMPLE_DIR/backlog.json\"; echo '  2 passed (1s)'"
    refused running '有进程没有结束' "$both; echo '  2 passed (1s)'; sh -c 'while :; do sleep 1; done' \"\$0/left\" >/dev/null 2>&1 &"
    part good 2 'control.json backlog.json' sh -c "$both; echo '  2 passed (1s)'"
    must test -e "$SAMPLE_DIR/good.valid"
    must test ! -e "$SAMPLE_DIR/good.failed"
    # The caller had RESEND=attachment (below): gone here, and refused where it is not.
    part clean 0 '' sh -c '[ -z "${RESEND+x}" ]'
    must test -e "$SAMPLE_DIR/clean.valid"
    for name in 'RESEND=attachment TWO=service:RESEND is of another' 'TWO=day:it is size, page or service'; do
        if (cd frontend/web && env ${name%%:*} node_modules/.bin/playwright test -c perf/perf.config.ts --project=chromium two.perf) >"$tmp/said" 2>&1; then must false; fi
        must grep -q "${name#*:}" "$tmp/said"
    done
    if compgen -G "$tmp/d-*" >/dev/null || compgen -G "$tmp/template-*" >/dev/null; then must false; fi
    must node "$tests/two.mjs" check
    failed=0
}
sample() {
    if [[ -n ${2:-} && $2 != smoke ]]; then exit 2; fi
    RESEND=attachment bash "$0" check >"$tmp/said" 2>&1 || { cat "$tmp/said"; exit 1; }
    SAMPLE_DIR=$(mktemp -d "$out/$1.XXXXXX")
    export SAMPLE_DIR
    echo "$SAMPLE_DIR"
    echo "$1" >"$SAMPLE_DIR/mode"
    echo "$(uname -srm)，$(getconf _NPROCESSORS_ONLN) 核，提交 $(git rev-parse HEAD 2>/dev/null || echo 未知)$(git diff --quiet HEAD 2>/dev/null || echo ' 加未提交的改动')" >"$SAMPLE_DIR/where"
    if [[ ${2:-} == smoke ]]; then export PERF_SMOKE=1; touch "$SAMPLE_DIR/smoke"; fi
}
report() {
    node "$tests/two.mjs" "$SAMPLE_DIR" || exit 1
    [[ $failed == 0 ]]
}
case "${1:-}" in
    prepare)
        ready
        (cd frontend/web && node_modules/.bin/tsc -b && node_modules/.bin/vite build)
        cargo build --offline --locked --release -p workriver --features dev --bin workriver-next
        cargo test --offline --locked --release -p workriver --test process --no-run ;;
    linux)
        sample linux "${2:-}"
        if [[ -n ${PERF_SMOKE:-} ]]; then counts='20 100' AGENTS=2 ROWS=40000 COMMANDS=400 PROFILE=year/10
        else
            counts='20 1000 12000' AGENTS=20 ROWS=216000 COMMANDS=1440 PROFILE=year
            df -Pk "$tmp" . | awk 'NR>1 { print "free KiB:", $4; if ($4<20971520) exit 1 }'
        fi
        export AGENTS ROWS COMMANDS PROFILE
        ready
        part size 1 size.json perf size
        for n in $counts; do ready; part "joining-$n" 0 "joining-$n.jsonl" joining "$n"; done
        ready
        part day 2 'control.json backlog.json' perf service
        report ;;
    page)
        sample page "${2:-}"
        export AGENTS=1 ROWS=216000 COMMANDS=1440
        if [[ -n ${PERF_SMOKE:-} ]]; then COMMANDS=400; fi
        ready
        part day 2 'control.json backlog.json' perf page
        report ;;
    check) check ;;
    *) sed -n '2,8p' "$0" >&2; exit 2 ;;
esac
