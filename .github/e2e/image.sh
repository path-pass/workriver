#!/usr/bin/env bash
# Builds the image the page's tests run in (Dockerfile) as TAG. Refuses when its Playwright is not
# the lockfile's: the browsers would not be found.
set -euo pipefail
[[ $# == 1 ]] || { echo "usage: $0 TAG" >&2; exit 2; }
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
root=$here/../..
locked=$(awk '/^      .@playwright\/test.:/ {p = 1} p && /^        version:/ {print $2; exit}' "$root/frontend/web/pnpm-lock.yaml")
image=$(sed -nE 's|^FROM mcr\.microsoft\.com/playwright:v([0-9.]+)-.*|\1|p' "$here/Dockerfile")
node=$(sed -nE 's/^node = "([0-9.]+)"$/\1/p' "$root/mise.toml")
[[ -n $locked && $locked == "$image" ]] || { echo "Playwright is '$locked' in pnpm-lock.yaml and '$image' in $here/Dockerfile: change its tag and digest" >&2; exit 1; }
[[ -n $node ]] || { echo "no node version in mise.toml" >&2; exit 1; }
# The Dockerfile alone is the context: nothing of the repository enters the image.
docker build --tag "$1" --build-arg "NODE=$node" - <"$here/Dockerfile"
