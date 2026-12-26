#!/usr/bin/env bash
# Says a job's summary three ways: the log, the run's page, and a notice that `gh run view <id>`
# prints. usage: say.sh TITLE FILE
set -euo pipefail
cat "$2"
{ echo '```'; cat "$2"; echo '```'; } >>"$GITHUB_STEP_SUMMARY"
echo "::notice title=$1::$(perl -0pe 's/\n\z//; s/%/%25/g; s/\n/%0A/g' "$2")"
