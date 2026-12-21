#!/usr/bin/env bash
# Repository build script. The installed package needs only its native binaries and shell utilities.
set -euo pipefail
umask 022
worker_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)
repo=$(git -C "$worker_dir" rev-parse --show-toplevel)
[[ $(git -C "$repo" branch --show-current) == linux-worker-rust-beta ]]
[[ -z $(git -C "$repo" status --porcelain --untracked-files=normal) ]]
export CHUTE_BUILD_COMMIT
CHUTE_BUILD_COMMIT=$(git -C "$repo" rev-parse HEAD)
export SOURCE_DATE_EPOCH
SOURCE_DATE_EPOCH=$(git -C "$repo" log -1 --format=%ct)
export CARGO_ENCODED_RUSTFLAGS
CARGO_ENCODED_RUSTFLAGS=$'-Ctarget-cpu=x86-64\x1f--remap-path-prefix='"$repo"=/chute
cd -- "$worker_dir"
cargo build --release --locked --target x86_64-unknown-linux-gnu
target=${CARGO_TARGET_DIR:-"$worker_dir/target"}
[[ $target == /* ]] || target=$worker_dir/$target
out=${1:-"$repo/dist/linux-beta"}
mkdir -p -- "$out"
out=$(cd -- "$out" && pwd -P)
stage=$(mktemp -d -- "$out/.package.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
bundle=$stage/Chutey-Linux-x86_64
mkdir -- "$bundle"
install -m 0755 -- "$target/x86_64-unknown-linux-gnu/release/chutey-worker" \
    "$target/x86_64-unknown-linux-gnu/release/chutey-qualify" "$bundle/"
install -m 0755 -- package/install.sh package/uninstall.sh "$bundle/"
install -m 0644 -- package/install-common.sh package/README.md package/STORE-CHECKLIST.md \
    package/chutey-linux.service.in "$repo/LICENSE" Cargo.lock "$bundle/"
cargo metadata --locked --format-version 1 --filter-platform x86_64-unknown-linux-gnu |
    python3 package/notices.py "$bundle"
{
    printf 'source_commit=%s\nsource_date_epoch=%s\n' "$CHUTE_BUILD_COMMIT" "$SOURCE_DATE_EPOCH"
    printf 'baseline_commit=4c6a9a89620a7de63a0331bbd7f1f5bf403b5d3a\n'
    printf 'target=x86_64-unknown-linux-gnu\ncpu=x86-64\n'
    rustc --version --verbose
    cargo --version
    cc --version | sed -n '1p'
    for executable in chutey-worker chutey-qualify; do
        printf '\n%s\n' "$executable"
        readelf -l "$bundle/$executable" | awk '/Requesting program interpreter/'
        readelf -d "$bundle/$executable" | awk '/NEEDED/'
        readelf --version-info "$bundle/$executable" | { grep -oE 'GLIBC_[0-9.]+' || true; } | sort -Vu | tail -n 1
    done
} > "$bundle/BUILDINFO"
(
    cd -- "$bundle"
    LC_ALL=C find . -type f ! -name SHA256SUMS -print0 | LC_ALL=C sort -z | xargs -0 sha256sum > SHA256SUMS
    sha256sum -c --quiet SHA256SUMS
)
archive=Chutey-Linux-x86_64.tar.gz
tar --sort=name --mtime="@$SOURCE_DATE_EPOCH" --owner=0 --group=0 --numeric-owner \
    -C "$stage" -cf - Chutey-Linux-x86_64 | gzip -n > "$stage/$archive"
mv -Tf -- "$stage/$archive" "$out/$archive"
(cd -- "$out" && sha256sum "$archive" > "$archive.sha256")
printf '%s\n' "$out/$archive"
