#!/usr/bin/env bash
# A throwaway Immich server for the write paths, never a real library.
#
#   test-immich.sh test   start a fresh server, run the tests that need it, remove it again
#   test-immich.sh up     start a fresh server and print its address and an API key
#   test-immich.sh down   remove the server and everything on it
#
# Needs Docker with Compose, curl, jq and ImageMagick. ELEA_TEST_IMMICH_PORT picks the port (2284).
set -euo pipefail
cd "$(dirname "$0")/.."

compose=(docker compose --progress quiet --file scripts/test-immich/compose.yml)
port=${ELEA_TEST_IMMICH_PORT:-2284}
address="http://127.0.0.1:$port"
photos=8

api() {
  local method=$1 path=$2
  shift 2
  curl --silent --show-error --fail-with-body --request "$method" "$address/api/$path" "$@"
}

down() {
  "${compose[@]}" down --volumes --remove-orphans >/dev/null 2>&1
}

# Starts an empty server with an admin account and a few photos, and prints an API key for it.
up() {
  down
  "${compose[@]}" up --detach
  for _ in $(seq 120); do
    if api GET server/ping >/dev/null 2>&1; then
      break
    fi
    sleep 1
  done
  api GET server/ping >/dev/null

  local email=admin@example.com password=throwaway token key scratch
  api POST auth/admin-sign-up --json "{\"email\":\"$email\",\"password\":\"$password\",\"name\":\"Ada\"}" >/dev/null
  token=$(api POST auth/login --json "{\"email\":\"$email\",\"password\":\"$password\"}" | jq -r .accessToken)
  key=$(api POST api-keys --header "Authorization: Bearer $token" \
    --json '{"name":"tests","permissions":["all"]}' | jq -r .secret)

  scratch=$(mktemp -d)
  for i in $(seq "$photos"); do
    magick -size 320x240 "xc:hsl($((i * 50)),60%,50%)" "$scratch/photo-$i.jpg"
    api POST assets --header "x-api-key: $key" --form "assetData=@$scratch/photo-$i.jpg" \
      --form-string "fileCreatedAt=2026-0$i-01T12:00:00.000Z" \
      --form-string "fileModifiedAt=2026-0$i-01T12:00:00.000Z" >/dev/null
  done
  rm -rf "$scratch"
  printf '%s\n' "$key"
}

case ${1:-} in
  test)
    trap down EXIT
    key=$(up)
    ELEA_TEST_IMMICH_SERVER=$address ELEA_TEST_IMMICH_KEY=$key \
      cargo test --package elea-immich --locked -- --ignored --test-threads 1
    ;;
  up)
    key=$(up)
    echo "Immich runs at $address with $photos photos. API key:"
    echo "$key"
    ;;
  down)
    down
    ;;
  *)
    sed -n '2,8p' "$0" | sed 's/^# \{0,1\}//'
    exit 2
    ;;
esac
