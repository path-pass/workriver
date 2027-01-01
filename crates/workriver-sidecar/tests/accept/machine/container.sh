#!/bin/bash
# The bundle's proof before any machine is made (docs/design/next/accept-ec2.md, section 7): the
# bundle unpacked in a fresh Ubuntu 24.04 container of its architecture, setup.sh run in it, then
# run.sh dry for both harnesses, as on the machine. No AWS host is reached: the proxy opens
# another host instead (ACCEPT_PROXY_HOST, the npm registry, which setup.sh reaches anyway) and
# a live run is refused with it. Needs docker; the container gets NET_ADMIN for the rule, IPv6 on
# its loopback for the rule's checks, and no seccomp filter (below).
#
#   bash crates/workriver-sidecar/tests/accept/machine/container.sh BUNDLE_DIR [arm64|amd64] [signin|path-codex|path-claude]
#
# For a path rehearsal, set ACCEPT_REHEARSAL_OUT to a new directory outside
# the checkout, or let the script create one under TMPDIR.
# BUNDLE_DIR: bundle.sh's output (accept-bundle-<arch>.tar.gz and its .sha256). Prints each run's
# verdict lines and exit, the time taken, and the container's peak memory (cgroup v2). Only when
# both dry runs passed does it write the digest it proved (accept-bundle-<arch>.proved), which
# ec2.sh's create requires; a failed proof writes none. NOTE: setup.sh installs, and the dry runs
# start, the real Codex and Claude Code CLIs in the container (against the stand-ins: no key, no
# account, no model).
#
# With `signin`: the signin mode's proof alone, and no real harness. Neither setup.sh nor any
# harness runs: python3 and openssl from Ubuntu's archive, then the bundle's own signin_test.py
# (the driver and the fixture against a fake CLI, loopback) and signin_state_test.sh (the hosts
# file and nat rule code against a fake iptables). It writes accept-bundle-<arch>.proved-signin,
# which ec2.sh's `create signin` accepts and the other modes do not.
set -euo pipefail

dir=$(cd "${1:?the bundle folder}" && pwd)
arch=${2:-arm64}
proof=${3:-}
case "$arch" in arm64|amd64) ;; *) echo "container: arm64 or amd64" >&2; exit 2 ;; esac
case "$proof" in ""|signin|path-codex|path-claude) ;; *) echo "container: the third argument is signin, path-codex, path-claude or nothing" >&2; exit 2 ;; esac
b=accept-bundle-$arch.tar.gz
[ -f "$dir/$b" ] && [ -f "$dir/accept-bundle-$arch.sha256" ] || { echo "container: no bundle in $dir" >&2; exit 2; }
# Ubuntu 24.04 as pulled for this proof (its index digest).
sha=$(cat "$dir/accept-bundle-$arch.sha256")
if [[ "$proof" != path-* ]]; then
  rm -f "$dir/accept-bundle-$arch.proved" "$dir/accept-bundle-$arch.proved-signin"
fi
image=ubuntu:24.04@sha256:168a88cc61bdd95c8f871e3903d4e0a525e340c2b28a70dadd6d1503ecc7c391
started=$(date +%s)
if [ "$proof" = signin ]; then
  docker run --rm --platform "linux/$arch" -v "$dir:/bundle:ro" -e SHA="$sha" -e B="$b" \
    "$image" bash -euo pipefail -c '
      echo "$SHA  /bundle/$B" | sha256sum -c - >/dev/null
      tar -xzf "/bundle/$B" -C /opt
      export DEBIAN_FRONTEND=noninteractive
      apt-get update -qq >/dev/null
      apt-get install -y -qq --no-install-recommends python3 openssl >/dev/null
      python3 -I /opt/accept/machine/signin_test.py
      bash /opt/accept/machine/signin_state_test.sh
      echo "container: peak memory $(( $(cat /sys/fs/cgroup/memory.peak) / 1048576 )) MiB"
    '
  echo "container: the signin proof passed in $(( $(date +%s) - started )) s (a fake CLI; no real harness ran)"
  echo "$sha" > "$dir/accept-bundle-$arch.proved-signin.part"
  mv "$dir/accept-bundle-$arch.proved-signin.part" "$dir/accept-bundle-$arch.proved-signin"
  exit 0
fi
set --
if [[ "$proof" == path-* ]]; then
  out=${ACCEPT_REHEARSAL_OUT:-}
  if [ -n "$out" ]; then
    mkdir -m 0700 "$out"
  else
    out=$(mktemp -d "${TMPDIR:-/tmp}/$proof.XXXXXX")
  fi
  out=$(cd "$out" && pwd)
  archive=accept-${proof#path-}-dry-container-$proof.tar.gz
  set -- -v "$out:/export" -e ARCHIVE="$archive" -e OWNER="$(id -u)" -e GROUP="$(id -g)"
fi
code=0
# seccomp=unconfined: Docker's default profile refuses the user namespace Codex's sandbox makes
# (an EC2 instance has no such filter; setup.sh checks the namespace either way).
docker run --rm --platform "linux/$arch" "$@" --cap-add NET_ADMIN --security-opt seccomp=unconfined --sysctl net.ipv6.conf.all.disable_ipv6=0 \
  --sysctl net.ipv6.conf.lo.disable_ipv6=0 -v "$dir:/bundle:ro" -e SHA="$sha" -e B="$b" -e "PROOF=$proof" \
  "$image" bash -euo pipefail -c '
    echo "$SHA  /bundle/$B" | sha256sum -c - >/dev/null
    tar -xzf "/bundle/$B" -C /opt
    export ACCEPT_CONTAINER=1
    if [[ "$PROOF" == path-* ]]; then
      bash /opt/accept/machine/setup.sh path
      h=${PROOF#path-}
      status=0
      ACCEPT_RUN_ID="container-$PROOF" bash /opt/accept/machine/run.sh dry "$h" cli_path | tee path.log || status=$?
      # Only the checked copy leaves, including on a failed or stopped run.
      if [ -f "/var/lib/accept/evidence/$ARCHIVE" ]; then
        install -m 0600 -o "$OWNER" -g "$GROUP" "/var/lib/accept/evidence/$ARCHIVE" "/export/$ARCHIVE"
      fi
      if [ "$status" != 0 ]; then exit "$status"; fi
      grep -qx "run: verdict cli_path PASS" path.log
      exit 0
    fi
    export ACCEPT_PROXY_HOST=registry.npmjs.org
    # No VPC here: the container'"'"'s own resolver stands in for it.
    ACCEPT_RESOLVER=$(awk '"'"'/^nameserver/ {print $2; exit}'"'"' /etc/resolv.conf); export ACCEPT_RESOLVER
    bash /opt/accept/machine/setup.sh
    code=0
    for h in codex claude; do
      name=container-$h-first
      ACCEPT_RUN_ID=$name bash /opt/accept/machine/run.sh dry "$h" > "/tmp/$name.log" 2>&1 || code=$?
      grep "^run: " "/tmp/$name.log" || tail -n 40 "/tmp/$name.log"
      [ "$code" = 0 ] || { tail -n 60 "/tmp/$name.log"; break; }
    done
    echo "container: peak memory $(( $(cat /sys/fs/cgroup/memory.peak) / 1048576 )) MiB"
    exit $code
  ' || code=$?
if [[ "$proof" == path-* ]] && [ -f "$out/$archive" ]; then
  echo "container: archive $out/$archive"
fi
if [ "$code" != 0 ]; then exit "$code"; fi
echo "container: the dry runs passed in $(( $(date +%s) - started )) s"
# An individual rehearsal does not certify the full bundle.
if [[ "$proof" == path-* ]]; then exit 0; fi
# Written whole, then renamed: the digest of the bundle these runs proved.
echo "$sha" > "$dir/accept-bundle-$arch.proved.part"
mv "$dir/accept-bundle-$arch.proved.part" "$dir/accept-bundle-$arch.proved"
