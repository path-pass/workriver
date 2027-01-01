#!/usr/bin/env bash
# The measurements with two machine services (perf.md 5). From the checkout's root, with the
# locked crates and node_modules there; nothing is installed and no network is used:
#   two.sh prepare              the page and the release binaries
#   two.sh linux [smoke]        a year's size, a backlog sent again (read), the two costs of joining
#   two.sh page [smoke]         a backlog of one agent sent again (Chromium, to the screen)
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
failed=0 # a part counts for nothing
stopped='' # why nothing more is measured
last='' # the part that runs, or ran last
leader='' # its process group
away='' # the bystander of `check`, not of any part
grace=150 # tenths of a second a process has to end in
most='' # seconds a part may take; none: as long as it needs
mkdir -p "$out"
tmp=$(mktemp -d "${TMPDIR:-/tmp}/tw.XXXXXX")
mkdir "$tmp/h"
mkfifo "$tmp/hold"
export HOME="$tmp/h" TMPDIR="$tmp" WORKRIVER_E2E_TMP="$tmp"
mine=$(ps -o pgid= -p $$ | tr -d ' ')
if [[ $(uname -s) == Darwin ]]; then every=-axEww; else every=axeww; fi
# What still runs, a line each: "own PID START" of the part's group, which only this run starts
# in (its first process stays until the end, so that the number is nobody else's); "other PID
# START" when the command or the environment names this run's directory (macOS does not show the
# environment of its own programs). That is a hint, no proof: it may be someone reading a log.
# False when the list cannot be had.
left() {
    LC_ALL=C ps "$every" -o pid=,pgid=,stat=,lstart=,command= | awk -v me=$$ -v mine="$mine" -v group="${leader:-none}" -v dir="$tmp/" '
        $1 == me { seen = 1 }
        $3 ~ /^Z/ || $1 == group || $2 == mine { next }
        { start = $4 " " $5 " " $6 " " $7 " " $8 }
        $2 == group { print "own", $1, start; next }
        index($0, dir) { print "other", $1, start }
        END { exit !seen }'
}
# Ends one of the group, if it is still the one that started then.
end() { # PID START
    local now
    now=$(LC_ALL=C ps -o pgid=,lstart= -p "$1" | awk '{ print $1, $2, $3, $4, $5, $6 }') || return 0
    if [[ -n $leader && $now == "$leader $2" ]]; then kill "$1" 2>/dev/null || true; fi
}
# Ends what the part left; `why` says what was wrong. Only the group is sent a signal: the agents'
# hosts, in groups of their own, end at a file in their data's directory (development builds).
settle() {
    local all whose pid start agents n
    if ! all=$(left); then stopped="查不了还有没有进程"; why="${why:+${why}；}$stopped"; return; fi
    [[ -n $all ]] || return 0
    why="${why:+${why}；}有进程没有结束"
    find "$tmp" -type d -name agents -prune | while read -r agents; do : >"${agents%/agents}/end"; done
    while read -r whose pid start; do
        if [[ $whose == own ]]; then end "$pid" "$start"; fi
    done <<<"$all"
    for ((n = 0; n < grace; n++)); do
        if ! all=$(left); then break; fi
        [[ -n $all ]] || return 0
        sleep 0.1
    done
    stopped="还有进程，归属不明的没有发信号：$(awk '{ printf "%s%s %s", (NR > 1 ? "，" : ""), $1, $2 }' <<<"${all:-查不了}")"
    why="${why}；$stopped"
}
fail() { # NAME WHY
    failed=1
    rm -f "${SAMPLE_DIR:?}/${1:?}.valid"
    echo "$2" | tee "$SAMPLE_DIR/$1.failed"
}
# Lets the part's first process go: the group is over.
let_go() {
    if [[ -z $leader ]]; then return; fi
    exec 8>&-
    wait "$leader" 2>/dev/null || true
    leader=''
}
# Whatever is found after the last part's own check came after it: it is that part's.
last_look() {
    local why=''
    settle
    if [[ -n $why && -n $last ]]; then fail "$last" "最后核对时$why"; fi
    [[ -z $why ]]
}
cleanup() {
    local rc=$? why=''
    trap - EXIT
    trap '' INT TERM
    [[ -z $away ]] || kill "$away" 2>/dev/null || true
    if [[ -n $leader ]]; then # interrupted in a part
        settle
        fail "$last" "中途被打断${why:+；$why}"
        let_go
    fi
    if ! last_look; then
        failed=1
        if [[ -e ${SAMPLE_DIR:-}/summary.zh-CN.md ]]; then node "$tests/two.mjs" "$SAMPLE_DIR" || true; fi
    fi
    if [[ $failed == 0 ]]; then rm -rf -- "${tmp:?}"; else rc=$((rc ? rc : 1)); echo "Kept $tmp" >&2; fi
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
# part NAME TESTS FILES COMMAND...: counts only once its command ended well, with exactly the tests
# of that kind passed (two.mjs, TESTS; none: ''), its files written and nothing of it running.
# NAME.valid or NAME.failed says so: two.mjs reads that before any number. The other parts go on,
# unless what this one left cannot be ended or told.
part() {
    local name=$1 kind=$2 files=$3 why='' f rc late='' from=$SECONDS
    shift 3
    last=$name
    if [[ -n $stopped ]]; then fail "$name" "没有跑：$stopped"; return; fi
    rm -f "${tmp:?}/rc"
    export PLAYWRIGHT_JSON_OUTPUT_FILE="$SAMPLE_DIR/$name.tests.json"
    exec 8<>"$tmp/hold"
    set -m
    (
        set +m
        exec 9<"$tmp/hold" 8>&-
        rc=0
        "$@" >"$SAMPLE_DIR/$name.log" 2>&1 9<&- || rc=$?
        echo "$rc" >"$tmp/rc"
        read -r _ <&9 || true # until this script lets go, or is gone
    ) </dev/null &
    leader=$!
    set +m
    while [[ ! -s $tmp/rc ]] && kill -0 "$leader" 2>/dev/null; do
        if [[ -n $most ]] && ((SECONDS - from >= most)); then late="没有跑完：超过 $most 秒，已停下"; break; fi
        sleep 0.2
    done
    kill -0 "$leader" 2>/dev/null || leader=''
    cat "$SAMPLE_DIR/$name.log"
    rc=$(cat "$tmp/rc" 2>/dev/null) || rc=不明
    [[ $rc == 0 ]] || why="命令失败，退出码 $rc"
    if [[ -z $why && -n $kind ]]; then why=$(node "$tests/two.mjs" ran "$kind" "$PLAYWRIGHT_JSON_OUTPUT_FILE" 2>&1) || why=${why:-用例结果读不了}; fi
    for f in $files; do [[ -n $why || -s $SAMPLE_DIR/$f ]] || why="缺 $f"; done
    settle
    let_go
    # What still ran then is what was stopped; what could not be stopped is said.
    if [[ -n $late ]]; then why="$late${stopped:+；$stopped}"; fi
    if [[ -z $why ]]; then touch "$SAMPLE_DIR/$name.valid" || fail "$name" '写不了结果'
    else fail "$name" "$why"; fi
}
# The tests of one kind (two.perf.ts), and what became of each in a file.
perf() { cd frontend/web && TWO=$1 node_modules/.bin/playwright test -c perf/perf.config.ts --project=chromium --reporter=list,json two.perf; }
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
        part "$1" service 'control.json backlog.json' sh -c "$3" "$tmp/check"
        must grep -q "$2" "$SAMPLE_DIR/$1.failed"
        must test ! -e "$SAMPLE_DIR/$1.valid"
        rm -f "${SAMPLE_DIR:?}/control.json" "${SAMPLE_DIR:?}/backlog.json"
    }
    local both='echo {} >"$SAMPLE_DIR/control.json"; echo {} >"$SAMPLE_DIR/backlog.json"; node '"$tests"'/two.mjs example' start
    local good="$both service >\"\$PLAYWRIGHT_JSON_OUTPUT_FILE\""
    grace=20
    refused day '退出码 1' "$good; exit 1"
    if node "$tests/two.mjs" "$SAMPLE_DIR" >"$tmp/said"; then must false; fi
    must grep -q '整组无效：命令失败，退出码 1' "$tmp/said"
    refused untold '用例结果读不了' "$both service >/dev/null"
    refused others '跑的不是这些用例' "$both page >\"\$PLAYWRIGHT_JSON_OUTPUT_FILE\"" # as many, and others
    refused missing '缺 backlog.json' "$good; : >\"\$SAMPLE_DIR/backlog.json\""
    # Its command line has nothing of this run's: ended all the same, and the next part runs.
    refused running '有进程没有结束$' "$good; sleep 300 & echo \$! >'$tmp/pid'"
    if kill -0 "$(cat "$tmp/pid")" 2>/dev/null; then must false; fi
    # One that does not end is ended at its own limit, and is lost alone: the next one counts.
    most=1
    refused long '没有跑完：超过 1 秒，已停下$' "$good; sleep 300 & echo \$! >'$tmp/pid'; wait"
    most=''
    if kill -0 "$(cat "$tmp/pid")" 2>/dev/null; then must false; fi
    part good service 'control.json backlog.json' sh -c "$good"
    must test -e "$SAMPLE_DIR/good.valid"
    must test ! -e "$SAMPLE_DIR/good.failed"
    # Found after the last part's own check: that part is taken back, in the table too.
    mv "$SAMPLE_DIR/day.failed" "$tmp/"
    part day service 'control.json backlog.json' sh -c "$good"
    must test -e "$SAMPLE_DIR/day.valid"
    # Another's process that only reads this run's log: left alone, and nothing more is measured.
    set -m
    tail -f "$SAMPLE_DIR/day.log" >/dev/null 2>&1 </dev/null &
    away=$!
    set +m
    until ps -o command= -p "$away" | grep -q '^tail'; do sleep 0.1; done
    if report >"$tmp/said" 2>&1; then must false; fi
    must grep -q '整组无效：最后核对时有进程没有结束；还有进程，归属不明的没有发信号：other '"$away" "$SAMPLE_DIR/summary.zh-CN.md"
    must kill -0 "$away"
    refused after '没有跑：还有进程' 'touch "$SAMPLE_DIR/ran"'
    must test ! -e "$SAMPLE_DIR/ran"
    # Nor is one of the group's number that started at another time.
    start=$(LC_ALL=C ps -o lstart= -p "$away" | awk '{ print $1, $2, $3, $4, $5 }')
    leader=$away
    end "$away" 'Mon Jan 1 00:00:00 2001'
    leader=1
    end "$away" "$start"
    must kill -0 "$away"
    leader=$away
    end "$away" "$start"
    leader=''
    wait "$away" 2>/dev/null || true
    if kill -0 "$away" 2>/dev/null; then must false; fi
    away=''
    # The list of processes cannot be had, or is not one.
    for name in 'return 1' 'return 0'; do
        stopped=''
        eval "ps() { $name; }"
        refused unlisted '查不了还有没有进程' "$good"
        unset -f ps
        must test -n "$stopped"
    done
    stopped=''
    # The caller had RESEND=attachment (below): gone here, and refused where it is not.
    part clean '' '' sh -c '[ -z "${RESEND+x}" ]'
    must test -e "$SAMPLE_DIR/clean.valid"
    for name in 'RESEND=attachment TWO=service:RESEND is of another' 'TWO=day:it is size, page or service'; do
        if (cd frontend/web && env ${name%%:*} node_modules/.bin/playwright test -c perf/perf.config.ts --project=chromium two.perf) >"$tmp/said" 2>&1; then must false; fi
        must grep -q "${name#*:}" "$tmp/said"
    done
    if compgen -G "$tmp/d-*" >/dev/null || compgen -G "$tmp/template-*" >/dev/null; then must false; fi
    must node "$tests/two.mjs" check
    failed=0 last=''
}
sample() {
    if [[ -n ${2:-} && $2 != smoke ]]; then exit 2; fi
    tools
    RESEND=attachment bash "$0" check >"$tmp/said" 2>&1 || { cat "$tmp/said"; exit 1; }
    SAMPLE_DIR=$(mktemp -d "$out/$1.XXXXXX")
    export SAMPLE_DIR
    echo "$SAMPLE_DIR"
    echo "$1" >"$SAMPLE_DIR/mode"
    # Without a repository (the rented machine has the files alone) the commit is the caller's to say.
    commit='未知（没有 git 仓库，以开机器的记录为准）'
    if git rev-parse HEAD >/dev/null 2>&1; then commit="$(git rev-parse HEAD)$(git diff --quiet HEAD || echo ' 加未提交的改动')"; fi
    echo "$(uname -srm)，$(getconf _NPROCESSORS_ONLN) 核，提交 $commit" >"$SAMPLE_DIR/where"
    if [[ ${2:-} == smoke ]]; then export PERF_SMOKE=1; touch "$SAMPLE_DIR/smoke"; fi
}
report() {
    last_look || true
    node "$tests/two.mjs" "$SAMPLE_DIR" || return 1
    [[ $failed == 0 ]]
}
# What the measurements call besides the locked packages: better missing now than after a build.
tools() {
    local t
    for t in node sqlite3 perl ps; do command -v "$t" >/dev/null || { echo "two.sh: no $t here" >&2; exit 1; }; done
    perl -MFcntl=:flock -e 1
    node -e "new (require('node:sqlite').DatabaseSync)(':memory:').prepare('SELECT * FROM dbstat').all()"
}
case "${1:-}" in
    prepare)
        tools
        ready
        (cd frontend/web && node_modules/.bin/tsc -b && node_modules/.bin/vite build)
        cargo build --offline --locked --release -p workriver --features dev --bin workriver-next
        cargo test --offline --locked --release -p workriver --test process --no-run ;;
    linux)
        sample linux "${2:-}"
        # Each queue has to outlast a sample, or none has both waiting. A rented Linux machine (8 cores)
        # sent 42,000 rows and 75 commands a second and took 0.42 s for a sample: it has room for all
        # ten samples, and the small sample fails from about a million rows or 1,900 commands a second.
        if [[ -n ${PERF_SMOKE:-} ]]; then large=100 AGENTS=2 ROWS=216000 COMMANDS=400 PROFILE=year/10
        else
            # Two and a half days of rows (a day is 216,000) and a day of commands: both have to be there
            # until the 53rd sample. Twenty agents slowed a sample to 1.0 s at 57,000 rows a second in a
            # container; the worst that was reckoned for the rented machine is 2.6 s at 66,000: 63 samples.
            large='1000 12000' AGENTS=20 ROWS=540000 COMMANDS=1440 PROFILE=year
            df -Pk "$tmp" . | awk 'NR>1 { print "free KiB:", $4; if ($4<20971520) exit 1 }'
        fi
        export AGENTS ROWS COMMANDS PROFILE
        ready
        part size size size.json perf size
        ready
        part joining-20 '' joining-20.jsonl joining 20
        # The costs with a large past come last, each with a limit: what they take on a machine is
        # known least, and neither may take the day or the report with it.
        ready
        part day service 'control.json backlog.json' perf service
        # A Mac took 93 s and 381 s; a rented machine made the small year's data six times slower.
        for n in $large; do ready; most=$((n > 1000 ? 2700 : 1200)); part "joining-$n" '' "joining-$n.jsonl" joining "$n"; done
        most=''
        report ;;
    page)
        sample page "${2:-}"
        # One agent's rows and commands until the 53rd sample: on a Mac up to 2.9 s a sample, 26,000
        # rows and 26 commands a second. A day of them (216,000 and 1,440) was gone after a few.
        export AGENTS=1 ROWS=4320000 COMMANDS=4320
        if [[ -n ${PERF_SMOKE:-} ]]; then ROWS=216000 COMMANDS=400; fi
        ready
        part day page 'control.json backlog.json' perf page
        report ;;
    check) check ;;
    *) sed -n '2,8p' "$0" >&2; exit 2 ;;
esac
