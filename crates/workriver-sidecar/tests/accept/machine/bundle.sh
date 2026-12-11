#!/bin/bash
# The bundle the throwaway machine runs (docs/design/next/accept.md, C): the dev daemon and the
# rig, built for Linux in a container on the machine that has the checkout, with this folder's
# scripts beside them. Nothing is compiled on the small instance.
#
#   bash crates/workriver-sidecar/tests/accept/machine/bundle.sh OUT [arm64|amd64]
#
# OUT: an empty or missing folder; it receives accept-bundle-<arch>.tar.gz and the Cargo cache
# the container used (OUT/cache), kept for the next build. The checkout is mounted read-only.
# Needs docker and the image rust:1-bookworm at the workspace's rust-version (checked).
set -euo pipefail

out=${1:?the output folder}
arch=${2:-arm64}
case "$arch" in arm64|amd64) ;; *) echo "bundle: arm64 or amd64" >&2; exit 2 ;; esac
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../../../../.." && pwd)
[ -f "$repo/Cargo.lock" ] || { echo "bundle: no checkout at $repo" >&2; exit 2; }
mkdir -p "$out/cache/registry" "$out/cache/target-$arch"
out=$(cd "$out" && pwd)
want=$(sed -n 's/^rust-version = "\(.*\)"/\1/p' "$repo/Cargo.toml")
image=rust:1-bookworm

docker run --rm --platform "linux/$arch" \
  -v "$repo:/src:ro" -v "$out/cache/registry:/usr/local/cargo/registry" -v "$out/cache/target-$arch:/target" \
  -e CARGO_TARGET_DIR=/target -e WANT="$want" -w /src "$image" bash -euo pipefail -c '
    got=$(rustc --version | cut -d" " -f2)
    case "$got" in "$WANT"|"$WANT".*) ;; *) echo "bundle: rustc $got, the workspace wants $WANT" >&2; exit 2 ;; esac
    cargo build --locked --release -p workriver --features dev --bin workriver-next
    cargo test --locked --release -p workriver-sidecar --test accept_real --no-run --message-format=json \
      | sed -n "s/.*\"executable\":\"\([^\"]*accept_real[^\"]*\)\".*/\1/p" > /target/accept_real.path
    test -s /target/accept_real.path
  '

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/accept/bin" "$stage/accept/machine"
cp "$out/cache/target-$arch/release/workriver-next" "$stage/accept/bin/"
rel=$(sed 's|^/target/||' "$out/cache/target-$arch/accept_real.path")
cp "$out/cache/target-$arch/$rel" "$stage/accept/bin/accept_real"
cp "$here/setup.sh" "$here/run.sh" "$here/proxy.py" "$stage/accept/machine/"
tar -czf "$out/accept-bundle-$arch.tar.gz" -C "$stage" accept
echo "bundle: $out/accept-bundle-$arch.tar.gz"
