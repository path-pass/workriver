#!/usr/bin/env bash
# Run from the workspace after building the page and the development binary.
# The release file stays in its own target. Nothing here installs it.
set -euo pipefail
target=$(mktemp -d "$PWD/target/product.XXXXXXXX")
dev=$PWD/target/debug/workriver-next

nm -C "$dev" > "$target/dev.symbols"
for symbol in workriver_sidecar::testing:: workriver::dev::fake_harness workriver::agents::sidecars::held_at; do
    grep -Fq "$symbol" "$target/dev.symbols" || { echo "invalid control: missing $symbol" >&2; exit 1; }
    echo "development control found $symbol"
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
if grep -Eq 'workriver_sidecar::testing::|workriver::dev::|fake_harness|workriver::(agents::sidecars|link::server)::(Gates|held_at)' "$target/product.symbols" ||
   grep -Eq -- '--fake-harness|FAKE_END|WORKRIVER_SIDECAR_FAIL|--seed-older' "$target/product.strings"; then
    echo 'development code in product' >&2
    exit 1
fi
echo "product checked: $product"
export PRODUCT_NODE
PRODUCT_NODE=$(node -p 'process.execPath')
WORKRIVER_PRODUCT="$product" cargo test --locked -p workriver --test entry -- --ignored product:: --test-threads=1 | tee "$target/result"
grep -Fq 'test result: ok. 2 passed;' "$target/result"
