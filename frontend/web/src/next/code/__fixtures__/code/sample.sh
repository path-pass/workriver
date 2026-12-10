#!/usr/bin/env bash
# Builds the page.
set -euo pipefail
if [ -n "$CI" ]; then
  echo "in CI" | tee build.log
fi
exit 0
