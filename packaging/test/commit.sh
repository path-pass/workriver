#!/usr/bin/env bash
# Which commit a run of release.yml builds and what its version is (packaging/commit.sh), against
# made-up answers of GitHub. Needs jq and nothing else: `gh` is a stand-in.
set -euo pipefail
here=$(cd -- "$(dirname -- "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
export ANSWERS=$tmp/answers
mkdir "$tmp/bin"
# gh api PATH [--jq FILTER]. GitHub gives the runs of one branch when asked for them.
cat >"$tmp/bin/gh" <<'GH'
#!/usr/bin/env bash
path=${2#repos/o/r/} filter=.
[[ ${3:-} != --jq ]] || filter=$4
cd "$ANSWERS" || exit 1
case $path in
    actions/workflows/suite.yml/runs*head_sha=4512a80b00000000000000000000000000000000*)
        only=$(sed -nE 's/.*&branch=([^&]+).*/\1/p' <<<"$path")
        jq --arg only "$only" '.workflow_runs |= map(select($only == "" or .head_branch == $only))' runs | jq -r "$filter" ;;
    actions/runs/*/jobs*) path=${path#actions/runs/}; jq -r "$filter" "jobs-${path%%/*}" ;;
    contents/packaging/install.sh*) cat install.sh ;;
    contents/Cargo.toml*) printf '[workspace.package]\nversion = "0.3.0"\n[dependencies]\nserde = { version = "1" }\n' ;;
    git/matching-refs/tags/v0.3.0) jq -r "$filter" tags ;;
    *) exit 1 ;;
esac
GH
chmod +x "$tmp/bin/gh"

commit=4512a80b00000000000000000000000000000000
asks='formats=$("$program" check-data --data "$data") || status=$?'
bad=0 count=0
# Each of RUNS is BRANCH:RESULT, the oldest first; RESULT is that of its job `whole-suite`, or
# `running` (the job has not ended) or `none` (the run ended before the job was made).
t() { # NAME WANT EVENT REF COMMIT RUNS [INSTALLER [TAGS]]: WANT is the version, or `no`
    local i=0 run said all=()
    rm -rf "$ANSWERS"
    mkdir "$ANSWERS"
    for run in $6; do
        i=$((i + 1))
        all+=("{\"id\":$i,\"run_number\":$i,\"head_branch\":\"${run%%:*}\"}")
        case ${run##*:} in
            none) echo '{"jobs":[]}' ;;
            running) echo '{"jobs":[{"name":"rust","conclusion":"success"},{"name":"whole-suite","conclusion":null}]}' ;;
            *) echo "{\"jobs\":[{\"name\":\"macos\",\"conclusion\":\"cancelled\"},{\"name\":\"whole-suite\",\"conclusion\":\"${run##*:}\"}]}" ;;
        esac >"$ANSWERS/jobs-$i"
    done
    (IFS=, && echo "{\"workflow_runs\":[${all[*]-}]}") >"$ANSWERS/runs"
    echo "${7-$asks}" >"$ANSWERS/install.sh"
    [[ ${8-} == unread ]] || echo "[${8-}]" >"$ANSWERS/tags"
    : >"$tmp/out"
    said=$(PATH=$tmp/bin:$PATH GH_REPO=o/r GITHUB_RUN_NUMBER=12 GITHUB_OUTPUT=$tmp/out GITHUB_SHA=$commit COMMIT=$5 \
        GITHUB_EVENT_NAME=$3 GITHUB_REF=$4 "$here/../commit.sh" 2>&1) || said="refused: $said"
    count=$((count + 1))
    # A refusal says why and gives nothing; a version comes with its commit.
    if [[ $2 == no ]]; then
        [[ $said != 'refused: '*::error::* || -s $tmp/out ]] || return 0
    elif [[ -z $said && $(<"$tmp/out") == "commit=$commit"$'\n'"version=$2" ]]; then
        return 0
    fi
    bad=$((bad + 1))
    echo "FAILED  $1: wanted $2, got $(xargs <"$tmp/out") $said" >&2
}

dispatch=workflow_dispatch main=refs/heads/main tag=refs/tags/v0.3.0 trial=0.3.0-main.12.g4512a80b
t 'a green commit of main' $trial $dispatch $main $commit main:success
t 'started on another branch' no $dispatch refs/heads/feat/x $commit main:success
t 'started on a tag' no $dispatch $tag $commit main:success
t 'no commit given' no $dispatch $main '' main:success
t 'a short id' no $dispatch $main 4512a80b main:success
t 'shell text for a commit' no $dispatch $main '$(id)";x' main:success
t 'red' no $dispatch $main $commit main:failure
t 'cancelled' no $dispatch $main $commit main:cancelled
t 'under way' no $dispatch $main $commit main:running
t 'cancelled while it waited' no $dispatch $main $commit main:none
t 'no run' no $dispatch $main $commit ''
t 'green on a release branch only' no $dispatch $main $commit release/0.3:success
t 'an installer that does not ask' no $dispatch $main $commit main:success 'echo installed'
t 'one that names it in a line of comment' no $dispatch $main $commit main:success "    # $asks"
t 'one that names it in a comment behind a command' no $dispatch $main $commit main:success "true # $asks"
t 'one that names it in what it prints' no $dispatch $main $commit main:success 'echo "ask it by: check-data --data $data"'
t 'one that asks the other question alone' no $dispatch $main $commit main:success '"$program" check-data --data "$data" --stopped'
t 'one that asks, with a comment behind it' $trial $dispatch $main $commit main:success "$asks # why"
t 'the installer as it is here' $trial $dispatch $main $commit main:success "$(<"$here/../install.sh")"
t 'a number that is tagged' no $dispatch $main $commit main:success "$asks" '{"ref":"refs/tags/v0.3.0"}'
t 'a number of which only v0.3.0-rc.1 is tagged' $trial $dispatch $main $commit main:success "$asks" '{"ref":"refs/tags/v0.3.0-rc.1"}'
t 'tags that cannot be read' no $dispatch $main $commit main:success "$asks" unread
t 'a tag, green on main' 0.3.0 push $tag '' main:success
t 'a tag, green on main, a release branch under way' 0.3.0 push $tag '' 'main:success release/0.3:running'
t 'a tag, red on main, green on a release branch' no push $tag '' 'main:failure release/0.3:success'
t 'a tag, no result on main, green on a release branch' 0.3.0 push $tag '' 'main:none release/0.3:success'
t 'a tag, a release branch first green, then red' no push $tag '' 'release/0.3:success release/0.3:failure'
t 'a tag, a release branch first red, then green' 0.3.0 push $tag '' 'release/0.3:failure release/0.3:success'
t 'a tag, green on a work branch only' no push $tag '' feat/x:success
t 'a tag of another number' no push refs/tags/v0.4.0 '' main:success
t 'a push of a branch' no push $main '' main:success
t 'a pull request' 0.3.0-pr.12.g4512a80b pull_request refs/pull/9/merge '' ''
[[ $bad == 0 ]] || { echo "$bad of $count failed" >&2; exit 1; }
echo "$count commits are built or refused as they must be"
