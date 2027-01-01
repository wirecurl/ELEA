#!/bin/bash
# Starts a Docker image of the server and checks that it answers, serves the web app and has its media tools.
# usage: scripts/smoke-image.sh <image> <amd64|arm64>
set -euo pipefail

[ $# -eq 2 ] || { echo "usage: $0 <image> <amd64|arm64>" >&2; exit 2; }
image=$1 arch=$2

name=$(docker run -d --platform "linux/$arch" -p 127.0.0.1::8470 -e ELEA_PUBLIC_URL=http://localhost:8470 "$image")
trap 'docker rm -fv "$name" > /dev/null' EXIT
address=$(docker port "$name" 8470/tcp)
for _ in $(seq 1 60); do curl -sf "$address/api/health" && break; sleep 2; done
curl -sf "$address/api/server"
curl -sf -o /dev/null "$address/"
script=$(curl -sf "$address/" | grep -o '/assets/index-[^"]*\.js')
curl -sf -o /dev/null -D - -H 'Accept-Encoding: gzip' "$address$script" | grep -i '^content-encoding: gzip'
docker exec "$name" elea-server invite-admin
docker exec "$name" sh -c 'vips --version && ffmpeg -version | head -1 && exiftool -ver && elea-raw --version'
docker exec "$name" ffmpeg -v error -f lavfi -i testsrc2=duration=1 -c:v libx264 -f null -
gap=$(docker exec "$name" elea-confine --check)
# QEMU passes on neither Landlock nor seccomp.
[ -z "$gap" ] || [ "$arch" = arm64 ] || { echo "the media tools are not confined: $gap" >&2; exit 1; }
