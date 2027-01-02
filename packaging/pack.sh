#!/usr/bin/env bash
# Packs a release, on Linux: PROGRAMS holds a folder for each build with its `workriver`. Leaves in
# OUT workriver-VERSION.tar.gz and notes.md, the text of the release or of the run that made a trial:
# the command that installs it, and whether the sidecar's protocol is that of the release published
# last. Needs gh, with GH_REPO and GH_TOKEN; it reads only.
set -euo pipefail
[[ $# == 3 ]] || { echo "usage: $0 VERSION PROGRAMS OUT" >&2; exit 2; }
version=$1 programs=$2 out=$3
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT

# An artifact of a workflow has lost its modes.
for build in linux-x86_64 linux-arm64 macos-arm64; do
    install -D -m 755 "$programs/$build/workriver" "$work/$version/$build/workriver"
done
install -m 755 "$here/install.sh" "$work/$version/install.sh"
mkdir -p "$out"
tar -czf "$out/workriver-$version.tar.gz" --owner=0 --group=0 --numeric-owner -C "$work" "$version"

source=crates/workriver-sidecar/src/protocol.rs
protocol() { sed -nE 's/^pub const PROTOCOL: u32 = ([0-9]+);$/\1/p' | grep .; }
now=$(protocol <"$here/../$source")
last=$(gh release list --exclude-drafts --limit 1 --json tagName --jq '.[].tagName')
if [[ -z $last ]]; then
    said="Sidecar protocol: $now. This is the first release."
else
    before=$(gh api -H 'Accept: application/vnd.github.raw' "repos/$GH_REPO/contents/$source?ref=$last" | protocol)
    if [[ $before == "$now" ]]; then
        said="Sidecar protocol: $now, not changed since $last. The other machines can be updated later, one at a time."
    else
        said="**Sidecar protocol: $now, changed; it was $before in $last.** Update every machine the same day: agents do not run on a machine that has the other one."
    fi
fi
paste='paste this on the machine that keeps the data: the always-on Linux machine, or your Mac if you use only that. On a Mac with the data elsewhere than ~/workriver-data, add the same `--data DIR` at its end every time.'
into="mkdir -p -m 700 ~/workriver &&" run="~/workriver/$version/install.sh"
case $GITHUB_EVENT_NAME in
    push)
        text="To install or update, $paste"
        command="$into curl -fL https://github.com/$GH_REPO/releases/download/v$version/workriver-$version.tar.gz | tar xz -C ~/workriver && $run" ;;
    workflow_dispatch)
        # The package is unpacked by its full name, so that of another run is not taken for it.
        text="A trial made from \`main\`, no release. Within 7 days, $paste It needs \`gh\`, signed in to GitHub."
        command="d=\$(mktemp -d) && gh run download $GITHUB_RUN_ID -R $GH_REPO -n package -D \"\$d\" && $into tar xzf \"\$d/workriver-$version.tar.gz\" -C ~/workriver && $run" ;;
    *) text='Built from a pull request, to check the build. It is not to be installed.' command='' ;;
esac
{
    printf '%s\n\n' "$text"
    [[ -z $command ]] || printf '```sh\n%s\n```\n\n' "$command"
    printf '%s\n' "$said"
} >"$out/notes.md"
