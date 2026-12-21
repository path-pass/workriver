#!/usr/bin/env bash
# From the workspace root. A made-up day of continuous output, not a measured average.
set -euo pipefail
ready() {
    df -Pk "${TMPDIR:-/tmp}" | awk 'NR==2 { print "free KiB:", $4; exit !($4>=20971520) }'
    if [[ $(uname -s) == Darwin ]]; then
        sysctl -n vm.loadavg | awk '{ print "one-minute load:", $2; exit !($2>0 && $2<40) }'
    else
        awk '{ print "one-minute load:", $1; exit !($1<40) }' /proc/loadavg
    fi
}
if [[ $# -gt 0 ]]; then
    exec bash crates/workriver/tests/approval.sh resend "$@"
fi
ready
cargo test --offline --locked --release -p workriver --test process --no-run
for agents in 1 20; do
    ready
    cargo test --offline --locked --release -p workriver --test process -- --output-day "$agents"
done
