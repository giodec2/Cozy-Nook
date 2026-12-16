#!/usr/bin/env bash
# Package the release executable from the current checkout. Run from the repository root.
set -euo pipefail

tag=${1:?Pass the tag, e.g. v1.0.0}
platform=${2:?Pass linux or windows}
version=$(awk -F '"' '/^version = /{print $2; exit}' Cargo.toml)
[[ "$tag" == "v$version" ]] || { echo "Tag $tag does not match Cargo.toml ($version)" >&2; exit 1; }
case "$platform" in
  linux) exe=cozy-nook ;;
  windows) exe=cozy-nook.exe ;;
  *) exit 2 ;;
esac
out="$PWD/target/packages/$platform"
name="cozy-nook-$version-$platform-x86_64"
mkdir -p "$out"
work=$(mktemp -d "$out/staging.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
stage="$work/cozy-nook"
mkdir -p "$stage/docs" "$stage/examples" "$stage/tests"
cp "target/release/$exe" LICENSE README.md "$stage/"
cp docs/*.md "$stage/docs/"
cp -R docs/images "$stage/docs/"
cp examples/mcp_house.py examples/Juniper-House.pdf "$stage/examples/"
cp tests/mcp_smoke.py "$stage/tests/"
# Models, fonts, textures and shaders are already embedded in the binary.
for file in assets/*/*.txt assets/*/*.md assets/packages/index.json assets/catalog/{categories,rooms}.jpg; do
  mkdir -p "$stage/$(dirname "$file")"
  cp "$file" "$stage/$file"
done
cd "$work"
if [[ $platform == linux ]]; then
  tar -czf "$name.tar.gz" cozy-nook
  tar -tzf "$name.tar.gz" > manifest.txt
  grep -Fxq 'cozy-nook/cozy-nook' manifest.txt
  mv "$name.tar.gz" "$out/"
else
  7z a -tzip "$name.zip" cozy-nook
  7z t "$name.zip"
  mv "$name.zip" "$out/"
fi
cd "$out"
