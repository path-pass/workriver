#!/bin/bash
# The bundle's proof before any machine is made (docs/design/next/accept-ec2.md, section 7): the
# bundle unpacked in a fresh Ubuntu 24.04 container of its architecture, setup.sh run in it, then
# run.sh dry for both harnesses, as on the machine. No AWS host is reached: the proxy opens
# another host instead (ACCEPT_PROXY_HOST, the npm registry, which setup.sh reaches anyway) and
# a live run is refused with it. Needs docker; the container gets NET_ADMIN for the rule, IPv6 on
# its loopback for the rule's checks, and no seccomp filter (below).
#
#   bash crates/workriver-sidecar/tests/accept/machine/container.sh BUNDLE_DIR [arm64|amd64]
#
# BUNDLE_DIR: bundle.sh's output (accept-bundle-<arch>.tar.gz and its .sha256). Prints each run's
# verdict lines and exit, the time taken, and the container's peak memory (cgroup v2). Only when
# both dry runs passed does it write the digest it proved (accept-bundle-<arch>.proved), which
# ec2.sh's create requires; a failed proof writes none.
set -euo pipefail

dir=$(cd "${1:?the bundle folder}" && pwd)
arch=${2:-arm64}
case "$arch" in arm64|amd64) ;; *) echo "container: arm64 or amd64" >&2; exit 2 ;; esac
b=accept-bundle-$arch.tar.gz
[ -f "$dir/$b" ] && [ -f "$dir/accept-bundle-$arch.sha256" ] || { echo "container: no bundle in $dir" >&2; exit 2; }
# Ubuntu 24.04 as pulled for this proof (its index digest).
sha=$(cat "$dir/accept-bundle-$arch.sha256")
rm -f "$dir/accept-bundle-$arch.proved"
image=ubuntu:24.04@sha256:168a88cc61bdd95c8f871e3903d4e0a525e340c2b28a70dadd6d1503ecc7c391
started=$(date +%s)
# seccomp=unconfined: Docker's default profile refuses the user namespace Codex's sandbox makes
# (an EC2 instance has no such filter; setup.sh checks the namespace either way).
docker run --rm --platform "linux/$arch" --cap-add NET_ADMIN --security-opt seccomp=unconfined --sysctl net.ipv6.conf.all.disable_ipv6=0 \
  --sysctl net.ipv6.conf.lo.disable_ipv6=0 -v "$dir:/bundle:ro" -e SHA="$sha" -e B="$b" \
  "$image" bash -euo pipefail -c '
    echo "$SHA  /bundle/$B" | sha256sum -c - >/dev/null
    tar -xzf "/bundle/$B" -C /opt
    export ACCEPT_PROXY_HOST=registry.npmjs.org
    # No VPC here: the container'"'"'s own resolver stands in for it.
    ACCEPT_RESOLVER=$(awk '"'"'/^nameserver/ {print $2; exit}'"'"' /etc/resolv.conf); export ACCEPT_RESOLVER
    bash /opt/accept/machine/setup.sh
    code=0
    for h in codex claude; do
      ACCEPT_RUN_ID=container-$h bash /opt/accept/machine/run.sh dry $h > /tmp/run-$h.log 2>&1 || code=$?
      grep "^run: " /tmp/run-$h.log || tail -n 40 /tmp/run-$h.log
      [ "$code" = 0 ] || { tail -n 60 /tmp/run-$h.log; break; }
    done
    echo "container: peak memory $(( $(cat /sys/fs/cgroup/memory.peak) / 1048576 )) MiB"
    exit $code
  '
echo "container: the dry runs passed in $(( $(date +%s) - started )) s"
# Written whole, then renamed: the digest of the bundle these runs proved.
echo "$sha" > "$dir/accept-bundle-$arch.proved.part"
mv "$dir/accept-bundle-$arch.proved.part" "$dir/accept-bundle-$arch.proved"
