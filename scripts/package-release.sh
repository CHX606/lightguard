#!/usr/bin/env bash
set -euo pipefail

: "${VERSION:?VERSION must be set}"
: "${TARGET:?TARGET must be set}"
: "${ARCH:?ARCH must be set}"
: "${OUT:?OUT must be set}"

name="lightguard-${VERSION}-${ARCH}"
stage="${OUT}/${name}"
tarball="${OUT}/${name}.tar.gz"
deb="${OUT}/${name}.deb"
checksums="${OUT}/SHA256SUMS"

mkdir -p "$OUT"
rm -rf "$stage" "$tarball" "$deb" "$checksums"
mkdir -p "$stage"

cargo build --release --locked --target "$TARGET"

cp "target/${TARGET}/release/lightguard" "$stage/lightguard"
cp config.toml.example "$stage/config.toml.example"
cp lightguard.service "$stage/lightguard.service"
cp LICENSE "$stage/LICENSE"
cp README.md "$stage/README.md"

tar -czf "$tarball" -C "$OUT" "$name"

if command -v cargo-deb >/dev/null 2>&1; then
  cargo deb --no-build --target "$TARGET" --output "$deb"
fi

(
  cd "$OUT"
  files=("$name.tar.gz")
  if [[ -f "$name.deb" ]]; then
    files+=("$name.deb")
  fi
  sha256sum "${files[@]}" > SHA256SUMS
)
