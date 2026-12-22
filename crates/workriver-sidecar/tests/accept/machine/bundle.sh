#!/bin/bash
# The bundle the throwaway machine runs (docs/design/next/accept.md, C): the product, dev daemon and
# rig, built for Linux in a container on the machine that has the checkout, with this folder's
# scripts beside them. Nothing is compiled on the small instance.
#
#   bash crates/workriver-sidecar/tests/accept/machine/bundle.sh OUT [arm64|amd64]
#
# OUT: an empty or missing folder; it receives accept-bundle-<arch>.tar.gz, its SHA-256
# (accept-bundle-<arch>.sha256, which ec2.sh passes to the machine), and the Cargo cache the
# container used (OUT/cache), kept for the next build. The checkout is mounted read-only. Needs
# docker; the image is pinned by digest (rust:1-bookworm as it was with rustc 1.100.0, the
# workspace's rust-version: checked again inside). Cargo runs 4 jobs (JOBS to change it); the
# build's time and the container's peak memory (cgroup v2 `memory.peak`) are printed.
set -euo pipefail

out=${1:?the output folder}
arch=${2:-arm64}
case "$arch" in arm64|amd64) ;; *) echo "bundle: arm64 or amd64" >&2; exit 2 ;; esac
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../../../../.." && pwd)
[ -f "$repo/Cargo.lock" ] || { echo "bundle: no checkout at $repo" >&2; exit 2; }
mkdir -p "$out/cache/registry" "$out/cache/target-$arch"
out=$(cd "$out" && pwd)
commit=$(git -C "$repo" rev-parse --verify HEAD)
stage=$(mktemp -d "${TMPDIR:-/tmp}/bundle.XXXXXX")
trap 'rm -rf "$stage"' EXIT
# The same committed tree supplies the programs and scripts. No ignored
# page build, local settings or uncommitted changes enter the container.
git -C "$repo" archive --prefix=source/ "$commit" | tar -mxf - -C "$stage"
repo=$stage/source
here=$repo/crates/workriver-sidecar/tests/accept/machine
want=$(sed -n 's/^rust-version = "\(.*\)"/\1/p' "$repo/Cargo.toml")
image=rust:1-bookworm@sha256:ade39a710ef85f3506cffcfec3e8a24ba090badef1dff2fb798f71d878833fea
jobs=${JOBS:-4}
started=$(date +%s)

docker run --rm --platform "linux/$arch" \
  -v "$repo:/src:ro" -v "$out/cache/registry:/usr/local/cargo/registry" -v "$out/cache/target-$arch:/target" \
  -e ACCEPT_COMMIT="$commit" -e CARGO_TARGET_DIR=/target -e WANT="$want" -e JOBS="$jobs" -w /src "$image" bash -euo pipefail -c '
    got=$(rustc --version | cut -d" " -f2)
    [ "$got" = "$WANT.0" ] || { echo "bundle: rustc $got, the workspace wants $WANT" >&2; exit 2; }
    CARGO_TARGET_DIR=/target/product cargo build --locked --release -j "$JOBS" -p workriver --no-default-features --bin workriver
    cargo build --locked --release -j "$JOBS" -p workriver --features dev --bin workriver-next
    cargo test --locked --release -j "$JOBS" -p workriver --test accept_prepare --no-run --message-format=json \
      | sed -n "s/.*\"executable\":\"\([^\"]*accept_prepare[^\"]*\)\".*/\1/p" > /target/accept_prepare.path
    test -s /target/accept_prepare.path
    cargo test --locked --release -j "$JOBS" -p workriver-sidecar --test accept_real --no-run --message-format=json \
      | sed -n "s/.*\"executable\":\"\([^\"]*accept_real[^\"]*\)\".*/\1/p" > /target/accept_real.path
    test -s /target/accept_real.path
    echo "bundle: peak memory of the build container: $(cat /sys/fs/cgroup/memory.peak 2>/dev/null || echo unknown) bytes"
  '

mkdir -p "$stage/accept/bin" "$stage/accept/machine/__fixtures__"
echo "$commit" > "$stage/accept/bin/commit"
cp "$out/cache/target-$arch/product/release/workriver" "$stage/accept/bin/"
(cd "$stage/accept/bin" && shasum -a 256 workriver > workriver.sha256)
echo "bundle: commit $commit, $(cat "$stage/accept/bin/workriver.sha256")"
cp "$out/cache/target-$arch/release/workriver-next" "$stage/accept/bin/"
rel=$(sed 's|^/target/||' "$out/cache/target-$arch/accept_prepare.path")
cp "$out/cache/target-$arch/$rel" "$stage/accept/accept_prepare"
rel=$(sed 's|^/target/||' "$out/cache/target-$arch/accept_real.path")
cp "$out/cache/target-$arch/$rel" "$stage/accept/bin/accept_real"
cp "$here/check.sh" "$here/machine_port.py" "$here/setup.sh" "$here/run.sh" "$here/proxy.py" "$here/broker.py" "$here/scan.py" "$here/upload.py" \
  "$here/signin.sh" "$here/signin_state.sh" "$here/signin_fixture.py" "$here/signin_cases.py" \
  "$here/signin_test.py" "$here/signin_state_test.sh" "$stage/accept/machine/"
# The signin mode's own tests, run by container.sh's signin proof: their stand-ins (a fake CLI, a
# fake iptables), never run by the machine's steps.
cp "$here/__fixtures__/fake_claude" "$here/__fixtures__/iptables" "$stage/accept/machine/__fixtures__/"
if [ "$(uname -s)" = Darwin ]; then
  COPYFILE_DISABLE=1 tar --no-xattrs --uid=0 --gid=0 --numeric-owner -czf "$out/accept-bundle-$arch.tar.gz" -C "$stage" accept
else
  tar --owner=0 --group=0 --numeric-owner -czf "$out/accept-bundle-$arch.tar.gz" -C "$stage" accept
fi
(cd "$out" && shasum -a 256 "accept-bundle-$arch.tar.gz" | cut -d' ' -f1 > "accept-bundle-$arch.sha256")
echo "bundle: $out/accept-bundle-$arch.tar.gz, sha256 $(cat "$out/accept-bundle-$arch.sha256"), built in $(( $(date +%s) - started )) s"
