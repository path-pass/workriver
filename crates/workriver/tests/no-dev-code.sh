#!/usr/bin/env bash
# Checks that the release build FILE holds no development code: product.sh's, and that of every
# program of a release (packaging/build.sh). With DEV, the development build of the same source, it
# checks first that what it looks for is found there.
# usage, from the workspace: no-dev-code.sh FILE [DEV]
set -euo pipefail
[[ $# == 1 || $# == 2 ]] || { echo "usage: $0 FILE [DEV]" >&2; exit 2; }
product=$1
dev=${2:-}
for tool in nm strings; do
    command -v "$tool" >/dev/null || { echo "$0 requires $tool to inspect the release binary" >&2; exit 1; }
done
target=$(mktemp -d)
trap 'rm -rf -- "$target"' EXIT
marks='opening-sent body-received chose-command chose-page chose-compare stored-answer'

if [[ -n $dev ]]; then
    nm -C "$dev" > "$target/dev.symbols"
    for symbol in workriver::store::OBSERVE_FLUSH workriver::dev::serve::seed_pause measure_main_write measure_writer workriver::dev::measure::machine workriver::dev::measure::service workriver_sidecar::testing::measure_mark trace_output_notice workriver::link::client::hold_output_half workriver::link::server::command::command_at 'workriver::store::machine::Record>?::observe_command' workriver_sidecar::testing:: workriver::dev::fake_harness workriver::agents::sidecars::held_at workriver::ids::machine_clock::hold workriver::ids::machine_clock::held 'workriver::store::output::Output>?::held_at'; do
        grep -Eq "$symbol" "$target/dev.symbols" || { echo "invalid control: missing $symbol" >&2; exit 1; }
        echo "development control found $symbol"
    done
    strings "$dev" > "$target/dev.strings"
    grep -Fq "/api/kept/{seq}" "$target/dev.strings"
    grep -Fq 'kept command test point' "$target/dev.strings" || { echo "invalid control: missing kept command test point" >&2; exit 1; }
    for mark in $marks; do
        grep -Fq "$mark" "$target/dev.strings" || { echo "invalid control: missing $mark" >&2; exit 1; }
        echo "development control found $mark"
    done
fi

cargo tree --locked -p workriver --no-default-features -e normal,features > "$target/features"
grep -q workriver-sidecar "$target/features"
if grep -E 'workriver feature "(dev|stand-in)"|workriver-sidecar feature "testing"|workriver-unit feature "seeded"' "$target/features"; then
    exit 1
fi
nm -C "$product" > "$target/product.symbols"
# An nm that cannot read this rustc's names finds nothing at all: that is no answer.
grep -Fq 'workriver_sidecar::host::' "$target/product.symbols" || { echo "nm shows no names of $product" >&2; exit 1; }
strings "$product" > "$target/product.strings"
grep -Fq "/api/kept/{seq}" "$target/product.strings"
if grep -Eq 'workriver::store::OBSERVE_FLUSH|measure_main_write|measure_writer|trace_output_notice|workriver::link::client::hold_output_half|workriver::link::server::command::command_at|workriver::store::machine::Record>?::observe_command|workriver_sidecar::testing::|workriver::dev::|workriver::ids::machine_clock::|fake_harness|workriver::store::output::Output>?::held_at|workriver::(agents::sidecars|link::server)::(Gates|held_at)' "$target/product.symbols" ||
   grep -Fq -f <(printf '%s\n' $marks) "$target/product.strings" ||
   grep -Eq -- '--fake-harness|FAKE_END|kept command test point|WORKRIVER_SIDECAR_FAIL|--seed-older' "$target/product.strings"; then
    echo 'development code in product' >&2
    exit 1
fi
echo "product checked: $product"
