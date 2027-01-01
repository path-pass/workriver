#!/usr/bin/env bash
# Builds the image the page's tests run in (Dockerfile) as TAG. Refuses a base without a full
# digest, and one whose Playwright, by its tag or by its own record, is not the lockfile's: the
# browsers would not be found.
set -euo pipefail
[[ $# == 1 ]] || { echo "usage: $0 TAG" >&2; exit 2; }
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
root=$here/../..
locked=$(awk '/^      .@playwright\/test.:/ {p = 1} p && /^        version:/ {print $2; exit}' "$root/frontend/web/pnpm-lock.yaml")
from=$(sed -nE 's/^FROM (.*)$/\1/p' "$here/Dockerfile")
node=$(sed -nE 's/^node = "([0-9.]+)"$/\1/p' "$root/mise.toml")
[[ -n $locked ]] || { echo "no Playwright version in pnpm-lock.yaml" >&2; exit 1; }
[[ $from =~ ^mcr\.microsoft\.com/playwright:v([0-9.]+)-[a-z]+@sha256:[0-9a-f]{64}$ ]] || { echo "$here/Dockerfile: FROM must name one Playwright image by version and full sha256 digest, not '$from'" >&2; exit 1; }
[[ ${BASH_REMATCH[1]} == "$locked" ]] || { echo "Playwright is '$locked' in pnpm-lock.yaml and '${BASH_REMATCH[1]}' in $here/Dockerfile: change its tag and digest" >&2; exit 1; }
[[ -n $node ]] || { echo "no node version in mise.toml" >&2; exit 1; }
# The Dockerfile alone is the context: nothing of the repository enters the image.
docker build --tag "$1" --build-arg "PLAYWRIGHT=$locked" --build-arg "NODE=$node" - <"$here/Dockerfile"
