#!/bin/sh
# Package the rattle-resume release binary and checksum it.
#
#   scripts/package.sh            build a tarball in dist/
#
# Output: dist/rattle-resume-<version>-<target>.tar.gz (rattle-resume binary,
# LICENSE, THIRD_PARTY_NOTICES.md and README.md) and a SHA256SUMS file next to
# it. The target triple comes from `rustc -vV` unless TARGET is set.
set -eu

cd "$(dirname "$0")/.."
VERSION=$(sh -c 'sed -n "s/^version = \"\(.*\)\"/\1/p" crates/resume-cli/Cargo.toml | head -1')
if [ -z "$VERSION" ]; then
  VERSION=$(cargo pkgid -p resume-cli 2>/dev/null | sed 's/.*[#@]//' || echo 0.1.0)
fi
TARGET=${TARGET:-$(rustc -vV | sed -n 's/^host: //p')}
NAME="rattle-resume-$VERSION-$TARGET"

if [ ! -x target/release/rattle-resume ]; then
  cargo build --release --locked
fi

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$WORK/$NAME"
cp target/release/rattle-resume "$WORK/$NAME/"
cp LICENSE THIRD_PARTY_NOTICES.md README.md "$WORK/$NAME/"
tar -C "$WORK" -czf "$WORK/$NAME.tar.gz" "$NAME"

mkdir -p dist
cp "$WORK/$NAME.tar.gz" "dist/$NAME.tar.gz"
cd dist
if command -v sha256sum >/dev/null 2>&1; then
  sha256sum "$NAME.tar.gz" > SHA256SUMS
else
  shasum -a 256 "$NAME.tar.gz" > SHA256SUMS
fi
echo "packaged dist/$NAME.tar.gz"
cat SHA256SUMS
