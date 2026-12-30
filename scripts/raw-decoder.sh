#!/bin/sh
# Builds elea-raw, which develops camera files, with the parts of LibRaw it needs, whose source is checked by SHA-256.
# usage: scripts/raw-decoder.sh <dir>
# The program becomes <dir>/elea-raw, with the licences beside it; the Dockerfile and `mise run raw:decoder` both use this
# script. CXX names another compiler, such as one for another architecture. It needs OpenMP, and zlib and libjpeg with
# their headers.
set -eu

version=0.22.3
sha256=789f3c33466210a1a0907f747a97c715d21bbf4af712f257fcbbd90111b227e4
[ $# -eq 1 ] || { echo "usage: $0 <dir>" >&2; exit 2; }
dir=$1
cxx=${CXX:-g++}
program="$(dirname "$0")/../crates/media/raw/elea-raw.cpp"
[ -n "$(find "$dir/elea-raw" -newer "$program" -newer "$0" 2> /dev/null)" ] && exit 0

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
curl --fail --silent --show-error --location --retry 5 --retry-all-errors --output "$work/libraw.tar.gz" \
  "https://www.libraw.org/data/LibRaw-$version.tar.gz"
echo "$sha256  $work/libraw.tar.gz" | sha256sum --check --status || { echo "LibRaw $version: wrong SHA-256" >&2; exit 1; }
tar -xzf "$work/libraw.tar.gz" -C "$work"
source="$work/LibRaw-$version"
mkdir "$work/objects"

# Files come from anywhere, so what the compiler can catch at run time it does. Without fused operations every
# processor rounds alike.
flags="-O2 -ffp-contract=off -fopenmp -fPIE -ffunction-sections -fdata-sections -fstack-protector-strong \
  -D_FORTIFY_SOURCE=3 -D_GLIBCXX_ASSERTIONS -DUSE_ZLIB -DUSE_JPEG -DNO_JASPER -DNO_LCMS"
# The files whose names end in _ph stand in for parts that a build can leave out.
find "$source/src" -name '*.cpp' ! -name '*_ph.cpp' ! -path '*/x3f/x3f_utils*' ! -name libraw_c_api.cpp -print0 |
  CXX="$cxx" FLAGS="$flags" OBJECTS="$work/objects" INCLUDE="$source" \
    xargs -0 -P "$(nproc)" -I {} \
    sh -c '$CXX -std=c++17 $FLAGS -w -I "$INCLUDE" -c "$1" -o "$OBJECTS/$(basename "$1" .cpp).o"' sh {}
# shellcheck disable=SC2086 # the flags are words of their own
$cxx -std=c++20 $flags -Wall -Wextra -Wpedantic -Wold-style-cast -Werror -isystem "$source" "$program" "$work"/objects/*.o \
  -pie -Wl,--gc-sections,-z,relro,-z,now -s -ljpeg -lz -o "$work/elea-raw"
mkdir -p "$dir"
cp "$source/COPYRIGHT" "$source/LICENSE.LGPL" "$dir/"
# The one part under another licence that asks for its text begins with it.
sed '/\*\//q' "$source/src/demosaic/dcb_demosaic.cpp" > "$dir/LICENSE.DCB"
mv "$work/elea-raw" "$dir/elea-raw"
