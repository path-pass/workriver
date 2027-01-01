#!/usr/bin/env bash
# Run from the workspace after building the page and the development binary.
# The release file stays in its own target, removed at the end. Nothing here installs it. With a
# path as argument, the file that passed every check is left there too, for what runs next.
set -euo pipefail
keep=${1:-}
base=$(cd "${CARGO_TARGET_DIR:-$PWD/target}" && pwd)
dev=$base/debug/workriver-next
[[ -f $dev ]] || { echo "invalid control: no development build $dev" >&2; exit 1; }
target=$(mktemp -d "$base/product.XXXXXXXX")
trap 'rm -rf -- "$target"' EXIT

CARGO_TARGET_DIR="$target/build" cargo build --locked --release -p workriver --bin workriver --no-default-features
product=$target/build/release/workriver
bash crates/workriver/tests/no-dev-code.sh "$product" "$dev"
export PRODUCT_NODE
PRODUCT_NODE=$(node -p 'process.execPath')
WORKRIVER_PRODUCT="$product" cargo test --locked -p workriver --test entry -- --ignored product:: --test-threads=1 | tee "$target/result"
grep -Fq 'test result: ok. 12 passed;' "$target/result"
if [[ -n $keep ]]; then
    mkdir -p -- "$(dirname -- "$keep")"
    cp -- "$product" "$keep"
fi
