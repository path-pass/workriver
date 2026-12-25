#!/usr/bin/env bash
# Run from the workspace after building the page and the development binary.
# The release file stays in its own target, removed at the end. Nothing here installs it. With a
# path as argument, the file that passed every check is left there too, for what runs next.
set -euo pipefail
keep=${1:-}
for tool in nm strings; do
    command -v "$tool" >/dev/null || { echo "product.sh requires $tool to inspect the release binary" >&2; exit 1; }
done
base=$(cd "${CARGO_TARGET_DIR:-$PWD/target}" && pwd)
dev=$base/debug/workriver-next
target=$(mktemp -d "$base/product.XXXXXXXX")
trap 'rm -rf -- "$target"' EXIT

nm -C "$dev" > "$target/dev.symbols"
for symbol in workriver::store::OBSERVE_FLUSH workriver::dev::serve::seed_pause measure_main_write measure_writer workriver::dev::measure::machine workriver::dev::measure::service workriver_sidecar::testing::measure_mark trace_output_notice workriver::link::client::hold_output_half workriver::link::server::command::command_at 'workriver::store::machine::Record>?::observe_command' workriver_sidecar::testing:: workriver::dev::fake_harness workriver::agents::sidecars::held_at workriver::ids::machine_clock::hold workriver::ids::machine_clock::held 'workriver::store::output::Output>?::held_at'; do
    grep -Eq "$symbol" "$target/dev.symbols" || { echo "invalid control: missing $symbol" >&2; exit 1; }
    echo "development control found $symbol"
done

strings "$dev" > "$target/dev.strings"
grep -Fq "/api/kept/{seq}" "$target/dev.strings"
grep -Fq 'kept command test point' "$target/dev.strings" || { echo "invalid control: missing kept command test point" >&2; exit 1; }
marks='opening-sent body-received chose-command chose-page chose-compare stored-answer'
for mark in $marks; do
    grep -Fq "$mark" "$target/dev.strings" || { echo "invalid control: missing $mark" >&2; exit 1; }
    echo "development control found $mark"
done

cargo tree --locked -p workriver --no-default-features -e normal,features > "$target/features"
grep -q workriver-sidecar "$target/features"
if grep -E 'workriver feature "(dev|stand-in)"|workriver-sidecar feature "testing"|workriver-unit feature "seeded"' "$target/features"; then
    exit 1
fi
CARGO_TARGET_DIR="$target/build" cargo build --locked --release -p workriver --bin workriver --no-default-features
product=$target/build/release/workriver
nm -C "$product" > "$target/product.symbols"
grep -Fq 'workriver_sidecar::host::' "$target/product.symbols"
strings "$product" > "$target/product.strings"
grep -Fq "/api/kept/{seq}" "$target/product.strings"
if grep -Eq 'workriver::store::OBSERVE_FLUSH|measure_main_write|measure_writer|trace_output_notice|workriver::link::client::hold_output_half|workriver::link::server::command::command_at|workriver::store::machine::Record>?::observe_command|workriver_sidecar::testing::|workriver::dev::|workriver::ids::machine_clock::|fake_harness|workriver::store::output::Output>?::held_at|workriver::(agents::sidecars|link::server)::(Gates|held_at)' "$target/product.symbols" ||
   grep -Fq -f <(printf '%s\n' $marks) "$target/product.strings" ||
   grep -Eq -- '--fake-harness|FAKE_END|kept command test point|WORKRIVER_SIDECAR_FAIL|--seed-older' "$target/product.strings"; then
    echo 'development code in product' >&2
    exit 1
fi
echo "product checked: $product"
export PRODUCT_NODE
PRODUCT_NODE=$(node -p 'process.execPath')
WORKRIVER_PRODUCT="$product" cargo test --locked -p workriver --test entry -- --ignored product:: --test-threads=1 | tee "$target/result"
grep -Fq 'test result: ok. 12 passed;' "$target/result"
if [[ -n $keep ]]; then
    mkdir -p -- "$(dirname -- "$keep")"
    cp -- "$product" "$keep"
fi
