#!/usr/bin/env bash
# Whether each named part of the page tests left its report, not empty, in a folder:
# `reports.sh DIR NAME...` looks for DIR/NAME.zip and names every one that is missing.
set -euo pipefail
dir=$1; shift
missing=0
for name in "$@"; do
  [ -s "$dir/$name.zip" ] && continue
  echo "::error title=no report::the page tests of $name left no report"
  missing=1
done
exit $missing
