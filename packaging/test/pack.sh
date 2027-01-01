#!/usr/bin/env bash
# What a run of release.yml says at its end (packaging/pack.sh), and that the command of a trial,
# pasted, installs the package it names and no other. It runs in a container of run.sh, as `me`:
# the programs and `gh` are stand-ins, and it installs in ~/workriver.
set -euo pipefail
here=$(cd -- "$(dirname -- "$0")" && pwd)
tmp=$(mktemp -d)
mkdir "$tmp/bin"
cat >"$tmp/bin/gh" <<'GH'
#!/usr/bin/env bash
case "$*" in
    'release list '*) echo v0.2.0 ;;
    'api '*'/protocol.rs?ref=v0.2.0') cat "$PROTOCOL" ;;
    'run download 77 -R o/r -n package -D '*) cp "$PACKAGE"/* "${!#}" ;;
    *) exit 1 ;;
esac
GH
chmod +x "$tmp/bin/gh"
export PATH=$tmp/bin:$PATH PACKAGE=$tmp/package PROTOCOL=$here/../../crates/workriver-sidecar/src/protocol.rs
export GH_REPO=o/r GITHUB_RUN_ID=77
for build in linux-x86_64 linux-arm64 macos-arm64; do
    mkdir -p "$tmp/programs/$build"
    echo '[ "$1" != init ] || { mkdir -p "$3" && echo "{}" > "$3/workriver.json"; }' >"$tmp/programs/$build/workriver"
done
fail() { echo "FAILED  $*" >&2; exit 1; }
pack() { # EVENT VERSION: the text, and its command
    rm -rf "$PACKAGE"
    GITHUB_EVENT_NAME=$1 "$here/../pack.sh" "$2" "$tmp/programs" "$PACKAGE"
    notes=$(<"$PACKAGE/notes.md")
    [[ $notes == *'not changed since v0.2.0'* ]] || fail "$1 says nothing of the protocol: $notes"
    command=$(grep 'install\.sh$' <<<"$notes") || command=''
}

pack push 0.3.0
[[ $command == *' https://github.com/o/r/releases/download/v0.3.0/workriver-0.3.0.tar.gz '* ]] || fail "a release: $notes"
pack pull_request 0.3.0-pr.12.g4512a80b
[[ -z $command && $notes == *'pull request'* ]] || fail "a pull request: $notes"

trial=0.3.0-main.12.g4512a80b
pack workflow_dispatch $trial
mv "$PACKAGE/workriver-$trial.tar.gz" "$PACKAGE/workriver-0.3.0-main.13.g4512a80b.tar.gz"
! sh -c "$command" >/dev/null 2>&1 || fail 'the package of another run was taken'
[[ -z $(ls -A ~/workriver) ]] || fail 'the package of another run was unpacked'
mv "$PACKAGE/workriver-0.3.0-main.13.g4512a80b.tar.gz" "$PACKAGE/workriver-$trial.tar.gz"
for _ in once again; do
    sh -c "$command" >/dev/null || fail "a trial: $command"
    [[ $(readlink ~/workriver/bin) == ~/workriver/$trial/linux-* ]] || fail 'the trial is not installed'
done
echo "the texts of a release, a trial and a pull request, and a trial's command"
