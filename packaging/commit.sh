#!/usr/bin/env bash
# The commit a run of release.yml builds, and the version it gets; the run's first step, before it
# takes anything of that commit. It asks GitHub, by gh, and refuses what has not passed the whole
# suite by itself. Needs GH_REPO, GH_TOKEN, and for a trial COMMIT, the full id of a commit of main.
set -euo pipefail
stop() { echo "::error::$*"; exit 1; }
api() { gh api "repos/$GH_REPO/$1" "${@:2}"; }

case $GITHUB_EVENT_NAME:$GITHUB_REF in
    workflow_dispatch:refs/heads/main) commit=$COMMIT kind=main only='&branch=main' ;;
    push:refs/tags/v*) commit=$GITHUB_SHA kind=release only='' ;;
    pull_request:*) commit=$GITHUB_SHA kind=pr ;;
    *) stop "a release is a tag v*, and a trial is started on main, not on $GITHUB_REF" ;;
esac
[[ $commit =~ ^[0-9a-f]{40}$ ]] || stop 'give the full id of a commit of main, 40 digits'

# Only a commit that was main's tip has a run of a push to main. The newest of them in which
# `whole-suite` has ended decides alone; only without one does a release branch's, for a tag.
if [[ $kind != pr ]]; then
    runs=$(api "actions/workflows/suite.yml/runs?event=push&per_page=100&head_sha=$commit$only" --jq '
        [.workflow_runs[] | select(.head_branch == "main" or (.head_branch | startswith("release/")))]
        | sort_by([.head_branch != "main", -.run_number])[].id')
    suite=''
    for run in $runs; do
        suite=$(api "actions/runs/$run/jobs?per_page=100" --jq '
            .jobs[] | select(.name == "whole-suite") | .conclusion | select(. == "success" or . == "failure")')
        [[ -z $suite ]] || break
    done
    [[ $suite == success ]] || stop "$commit has no green whole-suite of its own"
fi

file() { api "contents/$1?ref=$commit" -H 'Accept: application/vnd.github.raw'; }
installer=$(file packaging/install.sh)
# The call as it is made there: a message or a comment can name the command too.
grep -qF '$("$program" check-data --data "$data")' <<<"$(sed -E 's/(^|[[:space:]])#.*//' <<<"$installer")" ||
    stop "the installer of $commit does not ask before the format of the data changes"

version=$(file Cargo.toml | sed -nE 's/^version = "(.+)"$/\1/p')
if [[ $kind == release ]]; then
    [[ $GITHUB_REF == "refs/tags/v$version" ]] || stop "the tag is ${GITHUB_REF#refs/tags/} and the version in Cargo.toml $version"
else
    if [[ $kind == main ]]; then
        tagged=$(api "git/matching-refs/tags/v$version" --jq "any(.[]; .ref == \"refs/tags/v$version\")") || tagged=unknown
        [[ $tagged == false ]] || stop "$version is released already, or its tag cannot be read ($tagged). Raise the number on main first"
    fi
    # `g`, as git describe writes it: a part of digits alone must not begin with 0.
    version=$version-$kind.$GITHUB_RUN_NUMBER.g${commit:0:8}
fi
printf 'commit=%s\nversion=%s\n' "$commit" "$version" >>"$GITHUB_OUTPUT"
