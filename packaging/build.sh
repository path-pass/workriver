#!/usr/bin/env bash
# Builds a release's program for the machine this runs on, checks it and leaves it at
# target/release/workriver. The page is built before (pnpm build in frontend/web). VERSION goes into
# Cargo.toml and Cargo.lock here: a trial's has more in it than the number that is there.
# On Linux it is linked in AlmaLinux 8, with the rustc of mise.toml: a program runs on the glibc
# it was linked with (2.28 there) and on newer ones, never on an older one.
set -euo pipefail
[[ $# == 1 ]] || { echo "usage: $0 VERSION" >&2; exit 2; }
export VERSION=$1
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
page=$(cat frontend/web/dist/build.txt)
program=target/release/workriver
build=(cargo build --locked --release --target-dir target -p workriver --bin workriver --no-default-features)

perl -pi -e 's/^version = .*/version = "$ENV{VERSION}"/' Cargo.toml
cargo update --workspace

if [[ $(uname) == Linux ]]; then
    # The digest is the index of all architectures: docker buildx imagetools inspect almalinux:8
    docker build --tag workriver-build - <<'END'
FROM almalinux:8@sha256:768bedc30fe0a536adb0a65d2eddb7caad364e514fbddd0ae9e026975f590342
RUN dnf -q -y install gcc
END
    rust=$(rustc --print sysroot)
    docker run --rm --user "$(id -u):$(id -g)" -v "$rust:$rust:ro" -v "$PWD:$PWD" -w "$PWD" \
        -e PATH="$rust/bin:/usr/bin:/bin" -e CARGO_HOME="$PWD/target/cargo-home" workriver-build "${build[@]}"
else
    "${build[@]}"
fi

# Without the page the program builds as well, and serves "The page is not built".
grep -Fq "$page" "$program" || { echo "$program does not hold the page $page" >&2; exit 1; }
bash crates/workriver/tests/no-dev-code.sh "$program"
[[ $("$program" --version | tee /dev/stderr) == "workriver $VERSION" ]] || { echo "$program is not $VERSION" >&2; exit 1; }
