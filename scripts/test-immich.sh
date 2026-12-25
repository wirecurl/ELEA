#!/usr/bin/env bash
# A throwaway Immich server for the write paths, the desktop library and the import, never a real library.
#
#   test-immich.sh test   start a fresh server, run the tests that need it, remove it again
#   test-immich.sh up     start a fresh server and print its address and two API keys
#   test-immich.sh down   remove the server and everything on it
#
# Needs Docker with Compose, curl, jq, ImageMagick, ffmpeg and exiftool. ELEA_TEST_IMMICH_PORT picks the port (2284).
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

# Waits until the server has processed every upload, so later changes are not overwritten by its jobs.
settle() {
  local key=$1
  for _ in $(seq 120); do
    if [[ $(api GET queues --header "x-api-key: $key" |
      jq '[.[].statistics | .active + .waiting + .delayed] | add') == 0 ]]; then
      return
    fi
    sleep 1
  done
  echo "the Immich jobs did not finish" >&2
  return 1
}

# Uploads a file and prints the id of its asset.
upload() {
  local key=$1 file=$2 created=$3
  api POST assets --header "x-api-key: $key" --form "assetData=@$file" \
    --form-string "fileCreatedAt=$created" --form-string "fileModifiedAt=$created" | jq -r .id
}

change() {
  local key=$1 id=$2 json=$3
  api PUT "assets/$id" --header "x-api-key: $key" --json "$json" >/dev/null
}

# Gives Ben an account with what the import has to handle and prints an API key for it: a RAW and a JPEG of one
# exposure, a Live Photo, a favourite with a description, an archived photo and an album with the last two.
seed_import() {
  local token=$1 admin_key=$2 scratch=$3 email=ben@example.com password=throwaway key
  api POST admin/users --header "Authorization: Bearer $token" \
    --json "{\"email\":\"$email\",\"password\":\"$password\",\"name\":\"Ben\"}" >/dev/null
  token=$(api POST auth/login --json "{\"email\":\"$email\",\"password\":\"$password\"}" | jq -r .accessToken)
  key=$(api POST api-keys --header "Authorization: Bearer $token" \
    --json '{"name":"import","permissions":["all"]}' | jq -r .secret)

  local exposure=(-Make=FUJIFILM -Model=X-T5 "-DateTimeOriginal=2025:06:10 08:15:30" -SubSecTimeOriginal=25)
  magick -size 320x240 "xc:hsl(20,60%,50%)" "$scratch/DSCF0001.JPG"
  magick -size 320x240 "xc:hsl(20,60%,50%)" "$scratch/DSCF0001.tif"
  mv "$scratch/DSCF0001.tif" "$scratch/DSCF0001.DNG"
  exiftool -quiet -overwrite_original "${exposure[@]}" "$scratch/DSCF0001.JPG"
  exiftool -quiet -overwrite_original -DNGVersion=1.4.0.0 "${exposure[@]}" "$scratch/DSCF0001.DNG"
  magick -size 320x240 "xc:hsl(140,60%,50%)" "$scratch/IMG_0002.JPG"
  ffmpeg -loglevel error -f lavfi -i testsrc=duration=2:size=320x240:rate=15 -pix_fmt yuv420p "$scratch/IMG_0002.MOV"
  magick -size 320x240 "xc:hsl(200,60%,50%)" "$scratch/IMG_0003.JPG"
  magick -size 320x240 "xc:hsl(260,60%,50%)" "$scratch/IMG_0004.JPG"

  local created=2025-06-10T08:15:30.000Z still video favourite archived
  upload "$key" "$scratch/DSCF0001.JPG" "$created" >/dev/null
  upload "$key" "$scratch/DSCF0001.DNG" "$created" >/dev/null
  still=$(upload "$key" "$scratch/IMG_0002.JPG" "$created")
  video=$(upload "$key" "$scratch/IMG_0002.MOV" "$created")
  favourite=$(upload "$key" "$scratch/IMG_0003.JPG" "$created")
  archived=$(upload "$key" "$scratch/IMG_0004.JPG" "$created")
  settle "$admin_key"
  change "$key" "$still" "{\"livePhotoVideoId\":\"$video\"}"
  change "$key" "$favourite" '{"isFavorite":true,"description":"Snow on the hills"}'
  change "$key" "$archived" '{"visibility":"archive"}'
  api POST albums --header "x-api-key: $key" \
    --json "{\"albumName\":\"Trip\",\"assetIds\":[\"$favourite\",\"$archived\"]}" >/dev/null
  settle "$admin_key"
  printf '%s\n' "$key"
}

# Starts an empty server with an admin account and a few photos, and Ben's account for the import. Prints an API key
# for each, the admin's first.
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
    upload "$key" "$scratch/photo-$i.jpg" "2026-0$i-01T12:00:00.000Z" >/dev/null
  done
  printf '%s\n' "$key"
  seed_import "$token" "$key" "$scratch"
  rm -rf "$scratch"
}

case ${1:-} in
  test)
    trap down EXIT
    keys=$(up)
    ELEA_TEST_IMMICH_SERVER=$address ELEA_TEST_IMMICH_KEY=${keys%%$'\n'*} \
      cargo test --package elea-immich --package elea-library --locked -- --ignored --test-threads 1
    cargo build --package elea-media --locked
    ELEA_TEST_IMMICH_SERVER=$address ELEA_TEST_IMMICH_IMPORT_KEY=${keys##*$'\n'} \
      cargo test --package elea-server --locked -- --ignored
    ;;
  up)
    keys=$(up)
    echo "Immich runs at $address with $photos photos. API keys of the admin and of Ben, whose account is to import:"
    echo "$keys"
    ;;
  down)
    down
    ;;
  *)
    sed -n '2,8p' "$0" | sed 's/^# \{0,1\}//'
    exit 2
    ;;
esac
