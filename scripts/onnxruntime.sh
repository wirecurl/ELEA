#!/bin/sh
# Installs Microsoft's release of ONNX Runtime for this machine's architecture into <dir>, checked by SHA-256.
# usage: scripts/onnxruntime.sh <dir>
# elea-ml loads <dir>/libonnxruntime.so.<version>; the Dockerfile and `mise run ml:runtime` both use this script.
set -eu

version=1.31.0
case "$(uname -m)" in
  x86_64) arch=x64; sha256=cc5c72baf5ae5c8238a6841f0897227be2d02826b9cf98eaf02fdefaeeb03a57 ;;
  aarch64 | arm64) arch=aarch64; sha256=c5b8b3cca31f3d643a3b313b8f42e2d0f16a4fcefd02cda343d97bd5306afaab ;;
  *) echo "no ONNX Runtime release for $(uname -m)" >&2; exit 1 ;;
esac
[ $# -eq 1 ] || { echo "usage: $0 <dir>" >&2; exit 2; }
dir=$1
library="$dir/libonnxruntime.so.$version"
[ -f "$library" ] && exit 0

name="onnxruntime-linux-$arch-$version"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# GitHub refuses a download now and then with a 403, which only --retry-all-errors takes for passing.
curl --fail --silent --show-error --location --retry 5 --retry-all-errors --output "$work/$name.tgz" \
  "https://github.com/microsoft/onnxruntime/releases/download/v$version/$name.tgz"
echo "$sha256  $work/$name.tgz" | sha256sum --check --status || { echo "$name.tgz: wrong SHA-256" >&2; exit 1; }
tar -xzf "$work/$name.tgz" -C "$work"
mkdir -p "$dir"
cp "$work/$name/LICENSE" "$dir/LICENSE"
cp "$work/$name/ThirdPartyNotices.txt" "$dir/ThirdPartyNotices.txt"
cp "$work/$name/lib/libonnxruntime.so.$version" "$library.partial"
mv "$library.partial" "$library"
