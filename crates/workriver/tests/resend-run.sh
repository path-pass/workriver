#!/usr/bin/env bash
# Offline build checkout. One stage per rig run. Fetch the directory printed first.
set -euo pipefail
disk=(command_full_keeps_the_unsent_head command_position_and_answer_commit_together
      full_disk_during_a_post_leaves_no_decision sqlite_rollback_during_a_post_leaves_no_decision)
summary() {
    case $1 in
        disk)
            for name in "${disk[@]}"; do
                grep -E "^test .*::$name [.][.][.] ok$" "$2" || return 1
            done
            echo '磁盘满 4/4' ;;
        links)
            awk '
            /^(control|test) / {
                if ($NF!="ok" || seen[$2]++) exit 1
                k=$2; sub(/^[DM]-/,"",k)
                group=(k ~ /^K/ || k=="link_pause_commands") ? "K" : k ~ /^O/ ? "O" : k ~ /^(Start|End|Sweep|link_)/ ? "report" : "L1"
                if ($1=="control") {c[group]++; nc++} else {t[group]++; nt++}
                print
            }
            END {
                for (g in c) print g, c[g], "对照", t[g], "用例"
                print "合计", nc, "对照", nt, "用例。K 每项先共用目录，再分开目录，两次均成功才报一次。"
                if (c["L1"]!=16 || t["L1"]!=30 || c["O"]!=6 || t["O"]!=8 ||
                    c["report"]!=3 || t["report"]!=6 || c["K"]!=12 || t["K"]!=14) exit 1
            }' "$2" ;;
        workspace)
            # Only the consumer process harness omits its pass count.
            awk '/^test .* [.][.][.] ok [(][0-9.]+ s[)]$/ {timed++}
                 /^test result: ok[.] / {
                    if ($5=="failed:") process=timed
                    else {n+=$4; i+=$8}
                    timed=0
                 }
                 END {print "通过",n+process,"其中 consumer process",process,"忽略",i+0; if(!n || !process) exit 1}' "$2" || return 1
            summary disk "$2" ;;
        dev) grep -F 'Finished `dev` profile' "$2" ;;
        product) grep -F 'test result: ok. 2 passed;' "$2" ;;
        page)
            grep -E 'e2e|sqlite3|perl|webkit|chromium|typecheck' "$2" || return 1
            grep -q '^typecheck passed$' "$2" || return 1
            grep -E 'Tests +[1-9][0-9]* passed' "$2" ;;
    esac
}
verdict() {
    if [[ ${3:-0} == 0 ]] && summary "$1" "$2"; then
        echo 结论：通过
    else
        echo 结论：未通过
        return 1
    fi
}
if [[ $1 == summary ]]; then verdict "$2" "$3"; exit; fi
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
export CARGO_NET_OFFLINE=true CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
unset PROCESS_JOBS RUST_TEST_THREADS WORKRIVER_USER WORKRIVER_TOKEN
tests=crates/workriver/tests
out=.local/perf/approvals
mkdir -p "$out"
case $1 in
    prepare|traffic) exec bash "$tests/approval.sh" "$@" ;;
    none|hour|day|file|smoke)
        df -Pk "${TMPDIR:-/tmp}" . | awk 'NR>1 {print "free KiB:", $4; if ($4<20971520) exit 1}'
        if [[ $1 == smoke && $# == 1 ]]; then
            node "$tests/resend.mjs" check
            node "$tests/resend-traffic.mjs" check
            set -- smoke 1 mixed
        fi
        bash "$tests/approval.sh" resend "$@"
        if [[ $1 == day ]]; then
            # Select only complete groups. Keep the failed runs for inspection.
            shopt -s nullglob
            hour=("$out"/resend-hour-"$2"-"$3".*/summary.zh-CN.md)
            day=("$out"/resend-day-"$2"-"$3".*/summary.zh-CN.md)
            if [[ ${#hour[@]} != 1 || ${#day[@]} != 1 ]]; then
                echo "日组已完成，无法唯一配对。resend-hour-$2-$3 完整组 ${#hour[@]}，resend-day-$2-$3 完整组 ${#day[@]}。" >&2
                printf '%s\n' "${day[@]}" >&2
                exit 3
            fi
            node "$tests/resend.mjs" "${hour[0]%/*}" "${day[0]%/*}"
        fi
        exit ;;
    workspace|disk|links|product|page|dev) ;;
    *) exit 2 ;;
esac
tmp=$(mktemp -d "${TMPDIR:-/tmp}/rr.XXXXXX")
trap 'rm -rf -- "$tmp"' EXIT
mkdir "$tmp/h"
export HOME="$tmp/h" TMPDIR="$tmp" WORKRIVER_E2E_TMP="$tmp"
dir=$(mktemp -d "$out/$1.XXXXXX")
echo "$dir"
SECONDS=0
stage() {
    case $1 in
        dev) cargo build --locked -p workriver --features dev --bin workriver-next ;;
        disk) cargo test --locked -p workriver --lib -- "${disk[@]}" ;;
        workspace) ulimit -Sn 1024 || return 1; cargo test --locked --workspace --no-fail-fast ;;
        links) cargo test --locked -p workriver --test process -- --link all ;;
        product) bash "$tests/product.sh" ;;
        page)
            cd frontend/web || return 1
            node_modules/.bin/tsc -b || return 1
            echo 'typecheck passed'
            for tool in perl sqlite3; do command -v "$tool" || echo "$tool missing"; done
            node -e 'for (const name of ["chromium","webkit"]) console.log(name, require("node:fs").existsSync(require("@playwright/test")[name].executablePath()) ? "present" : "missing")' || return 1
            echo 'e2e skipped on rig: Chromium only, no sqlite3 provisioned. CI runs Chromium and WebKit.'
            NO_COLOR=1 node_modules/.bin/vitest run ;;
    esac
}
rc=0
stage "$1" 2>&1 | tee "$dir/run.log" || rc=$?
{
    echo "用时 $SECONDS 秒"
    verdict "$1" "$dir/run.log" "$rc"
} | tee "$dir/summary.zh-CN.md"
