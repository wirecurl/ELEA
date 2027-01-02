# Elea

A self-hosted photo library for a household, with a shared library the way Apple Photos does it, and clients for
desktop, web and phones.

Rules for changes: [CONTRIBUTING.md](CONTRIBUTING.md). Goals, design and the plan: [docs/concept.md](docs/concept.md).

## Layout

- `crates/protocol`: the API types shared by the server and Rust clients, and the generated `openapi.json`
- `crates/server`: the server and its HTTP API
- `crates/map`: draws the tiles of the map from vector tiles
- `crates/ml`: `elea-ml`, which runs the models of search, faces and text on ONNX Runtime in a process beside the server
- `crates/ml-protocol`: the messages between the server and `elea-ml`
- `crates/media`: metadata, thumbnails and video through exiftool, vips and ffmpeg, `elea-raw`, which develops camera
  files, and `elea-confine`, which keeps these tools to the files they work on
- `crates/immich`: the Immich API client with its read-only guard, for the import and the desktop app
- `crates/editing`: the state of a photo in the editor, its history in words, looks fitted to it, and drawing it
- `crates/code-text`: what the text of a QR code says and where it leads, for the apps
- `crates/android`: what the Android app has Rust compute, as methods of its Kotlin classes
- `crates/level`: how a photo has to be turned and tilted for what is upright in it to stand upright, by its lines
- `crates/retouch`: spots of a photo that show another part of it: draws them and finds what they show, and the same for red eyes
- `crates/align`: how the picture of a camera lies on the sensor data of its file, by comparing the two
- `crates/detail`: takes noise out of photos and sharpens them
- `crates/web`: what the web app has Rust compute, as WebAssembly modules
- `crates/library`: the local library of the desktop and the iOS app: store, sync, media cache, changes and search
- `crates/bridge`: the C++ bindings of that library for the desktop app
- `crates/ios`: the Swift bindings of that library for the iOS app
- `apps/web`: the web app
- `apps/linux`: the desktop app, in Qt Quick and C++
- `apps/android`: the Android app, see its [README](apps/android/README.md)
- `apps/ios`: the iOS app, see its [README](apps/ios/README.md)

## Development

Needs [mise](https://mise.jdx.dev); it brings the toolchains, lefthook and exiftool. From the system's packages the
server also needs vips (with HEIC and AVIF support) and ffmpeg, and to build its decoder of camera files a C++20 compiler
with OpenMP, zlib and libjpeg with their headers. The desktop app needs Qt 6.12 or later with Qt Quick, Qt Multimedia, Qt
Shader Tools, Qt Location, Qt Positioning, Qt D-Bus and Qt Linguist, ICU with its headers, dbus-daemon, CMake, Ninja and
the compiler.

```sh
mise install
lefthook install
(cd apps/web && pnpm install)
mise run dev:api      # server on :8470, data in .dev/; passkeys work at http://localhost:5470
mise run dev:web      # web app on :5470, proxies /api to the server
mise run dev:desktop  # desktop app, built in build/
mise run check        # format, lint, types, tests, translations, build
mise run openapi      # regenerate openapi.json and the web app's API types after changing the API
mise run test:immich  # Immich client, desktop library and import against a throwaway Immich in Docker
mise run test:desktop # tests of the desktop app and its library
mise run test:raw     # what becomes of real camera files, compared with fixed values (see below)
mise run test:ml      # the real search, face, text and subject models on your photos, with measurements (see below)
```

`scripts/test-immich.sh up` starts a throwaway Immich to try the desktop app against.

`mise run raw:decoder` builds `elea-raw`, which develops the sensor data of camera files with LibRaw, into
`.cache/raw-decoder`; the check runs it. The version of LibRaw and its SHA-256 are in `scripts/raw-decoder.sh`, for
the image, CI and here alike. Take a new version soon when its change log names a flaw a file could use, else for new
cameras: change both and run `mise run test:raw`. It develops the real camera files named in
`crates/media/tests/raws.tsv` and compares what becomes of them with the hashes there. They are CC0 from raw.pixls.us;
put them into `.cache/test-raws`, by these names from
[revelraw-sample-raw-files](https://github.com/tellodaniel/revelraw-sample-raw-files/releases). A camera that was
refused may have become readable, but no picture may change: edits already made on the sensor data would change with
it.

`mise run ml:runtime` puts ONNX Runtime, which `elea-ml` loads, into `.cache/onnxruntime`; the check runs it, and a
server started without it cannot search by what photos show, find faces, read text or find subjects. The tests use tiny
models checked into `crates/ml/testdata`, built by `scripts/ml-test-model.py`. `mise run test:ml` runs the real ones:
build the files of the search model into `.cache/siglip2/out` with `scripts/siglip2-model.py` (its docstring says how)
and put photos into `.cache/test-photos`, each named after what it shows, such as `dogbeach-1.jpg`. Unpack InsightFace's
`buffalo_l.zip` into `.cache/buffalo_l` and put photos into `.cache/test-faces`, in a directory for each person they
show. Put the three files of `PP_OCR` in `crates/server/src/text/mod.rs` into `.cache/pp-ocrv6` under the names given
there, and JPEGs into `.cache/test-texts`, beside `letter.jpg` a `letter.txt` with the words in it and nothing beside
those without text. Build the subject model into `.cache/birefnet-lite` with `scripts/subject-model.py` under the name
of `BIREFNET_LITE` in `crates/server/src/subjects/mod.rs`, and put upright JPEGs of up to 2048 px into
`.cache/test-subjects`, with names that start with `nothing` for those without a subject. For the sky it is the same with
`scripts/sky-model.py` and `skyseg.onnx` in `.cache/sky`, under the names of `EOMT_SKYSEG`, and with photos in
`.cache/test-skies`. Photos with several persons go into `.cache/test-groups`, and those with fewer under names that
start with `nothing`.

## Running with Docker

`ghcr.io/wirecurl/elea` holds the server, `elea-ml` with ONNX Runtime, the web app and the media tools, for
`linux/amd64` and `linux/arm64`. `0.9.0` is that release, `0.9` the newest one of 0.9 and `latest` the newest of all.

```yaml
# compose.yml
services:
  elea:
    image: ghcr.io/wirecurl/elea:0.9.0
    restart: unless-stopped
    ports:
      - "127.0.0.1:8470:8470"
    environment:
      TZ: Europe/Berlin
    volumes:
      - data:/data
      - derived:/derived
    mem_limit: 4g

volumes:
  data:
  derived:
```

- To update, raise the version in the file, then `docker compose pull` and `docker compose up -d`. A newer Elea brings
  the database up to date as it starts, and an older one does not open it any more;
  [docs/backup.md](docs/backup.md#returning-to-an-older-elea) says how to return to it.
- `/data` holds the originals, the database and its snapshots: back it up as described in
  [docs/backup.md](docs/backup.md). `/derived` holds thumbnails, transcodes, map tiles and the models and can
  be deleted. The originals can lie [on a NAS](#originals-on-a-nas) instead, the database cannot.
- The server runs as UID and GID 10001. A host directory mounted instead of a volume must be writable for it.
- To import from a disk on the server, mount it read-only and name it: `- /mnt/old-disk:/import:ro` under `volumes` and
  `ELEA_IMPORT_DIR: /import` under `environment`. UID 10001 must be able to read it.
- Elea is made to run in 4 GB of memory; `mem_limit` (or `docker run --memory 4g`) holds it to that.
- The media tools see only the file they work on and have no network, given a kernel from Linux 6.2 on with Landlock
  (`cat /sys/kernel/security/lsm` on the host names it). Docker's default settings let it through. Without it, as with
  the kernel of Raspberry Pi OS, the server works all the same and warns at start-up that the tools are not confined.
- The port is published on localhost only; put TLS in front, with a reverse proxy or Tailscale.
- `TZ` sets the time zone the daily jobs follow (`ELEA_NIGHTLY_AT`). The image holds the time zone database; without
  `TZ` it runs in UTC. The log line `daily jobs` at start-up names the zone in use.
- To build the image instead: `mise run docker:build` for this machine's platform, tagged `elea:dev`, or
  `mise run docker:build-all` for both; the foreign platform's runtime stages need QEMU registered with binfmt_misc.

## Originals on a NAS

With `ELEA_ORIGINALS_DIR` the originals, and what is uploaded and imported, go to a directory of their own, such as an
NFS share. The database stays in `ELEA_DATA_DIR` on a local disk: SQLite relies on locks and shared memory that network
file systems do not give, and a database on one can be damaged. Thumbnails stay local too, so looking at photos stays
fast.

```yaml
# compose.yml
services:
  elea:
    # … as above, with:
    environment:
      TZ: Europe/Berlin
      ELEA_ORIGINALS_DIR: /originals
    volumes:
      - data:/data
      - derived:/derived
      - originals:/originals

volumes:
  data:
  derived:
  originals:
    driver: local
    driver_opts:
      type: nfs
      o: addr=192.0.2.10,nfsvers=4.1,hard,rw
      device: ":/volume1/photos/elea"
```

- **Let Docker mount the share**, as here, rather than the host with a bind mount: without the NAS the container then
  does not start at all, instead of finding an empty directory. Docker does not try again by itself, so when the NAS
  came up after the server, run `docker compose up -d`.
- **When the NAS fails, leave the container running.** It goes on by itself once the NAS is back. Restarted without the
  NAS it does not come up, and the timeline is gone as well until you run `docker compose up -d`.
- `device` may be a directory inside a shared folder. It must exist, and be for Elea alone. The free space the server
  counts with is that of the whole volume.
- **UID 10001** must be able to read and write there. A NAS that maps all users to one account works too: Elea relies on
  neither owner nor permissions.
- `hard` makes the system wait for a NAS that does not answer; with `soft` a write can fail halfway.
- **Export with `sync`, not `async`.** With `async` the NAS reports files as written that are only in its memory, and
  phones delete their copy after that. On a Synology NAS it is the box *Enable asynchronous* in the NFS rules of the
  shared folder, and often ticked.
- `docker compose run --rm elea check-storage` tries out what the server does with files there. An SMB share works when
  this succeeds, but NFS is what Elea is made for.
- An existing library moves as described in [docs/backup.md](docs/backup.md#moving-the-originals-to-a-nas).

The server writes the file `elea-library.id` into the directory and works only where it finds it, so it never takes an
empty mount point or another share for the library. When the NAS goes away while it runs, timeline and previews keep
working. Uploads and phone backups are turned away and try again, and nothing counts as missing and nothing is deleted.
Everything goes on by itself once the NAS is back. Admins hear of it after five minutes.

## Configuration

The server reads its configuration from the environment and refuses to start when a value is invalid.

| Variable | Default | Meaning |
|---|---|---|
| `ELEA_ADDR` | `127.0.0.1:8470` | Address and port to listen on. `--addr` overrides it. |
| `ELEA_DATA_DIR` | required | Originals, the database (`elea.sqlite`) and snapshots. Back up this directory. |
| `ELEA_ORIGINALS_DIR` | unset | A directory for the originals instead, such as [a network share](#originals-on-a-nas), with what is uploaded and imported and a copy of the snapshots. It must exist and not overlap the other directories here. |
| `ELEA_DERIVED_DIR` | required | Thumbnails, previews, transcodes and map tiles. Can be deleted and rebuilt; must not overlap `ELEA_DATA_DIR`. |
| `ELEA_WEB_DIR` | unset | The built web app. When set, the server serves it for every path outside `/api`. |
| `ELEA_IMPORT_DIR` | unset | A folder on the server to import photos from, such as an old hard disk; it is only read. Admins see and import what is in it, everybody once an admin allows it, and Elea by itself every day once an admin turns that on. Must not overlap the two directories above. |
| `ELEA_PUBLIC_URL` | unset | The URL users reach the server at, e.g. `https://photos.example.org`. Used for invitation and album links, `Secure` cookies (with `https`), the origin check, passkeys and sign-in with an OIDC provider, which is off without it. Passkeys need a host name, not an IP address, and `https` unless it is `localhost`; otherwise they are off. |
| `ELEA_SECRET_KEY_FILE` | `<ELEA_DATA_DIR>/secret.key` | The key that encrypts stored secrets such as Immich API keys and OIDC client secrets, created with mode `0600` when the first secret is stored. Without it they cannot be read. Kept outside the data directory, a copy of the data alone reveals no secret; back the key up separately then. |
| `ELEA_MAX_UPLOAD_BYTES` | `53687091200` (50 GiB) | The largest file an upload may carry, in bytes. |
| `ELEA_NIGHTLY_AT` | `03:00` | When the daily jobs (database snapshot, scrub of the originals, imports from Immich and a server folder) run, as `HH:MM` in the server's time zone, unless an admin gives them a time of their own on the Jobs page. |
| `ELEA_MODELS_URL` | where they are published | A directory smart search, text recognition and subject selection download their model files from instead, an `http` or `https` address ending in `/`, such as a mirror on the local network. The files are checked by SHA-256 wherever they come from. |
| `ELEA_TRUSTED_PROXIES` | unset | The reverse proxies in front of the server, as comma-separated addresses and networks, e.g. `127.0.0.1, ::1` or `10.0.0.0/8`. Only for a request from one of them is the client's address taken from `X-Forwarded-For`; see [Behind a reverse proxy](#behind-a-reverse-proxy). |
| `TZ` | system | The server's time zone, e.g. `Europe/Berlin`; without it the system's, in the Docker image UTC. An unknown zone is logged as a warning and UTC is used. |

Directories are created when missing, except `ELEA_ORIGINALS_DIR`. Log verbosity follows `RUST_LOG` (default `info`).

## Behind a reverse proxy

Sign-in attempts and guessed album links are throttled per client address. Behind a reverse proxy every request
comes from the proxy, so all visitors share one limit, and one of them can lock out the rest. Set
`ELEA_TRUSTED_PROXIES` to the address the proxy connects from; the server then takes the client's address from
`X-Forwarded-For`, the right-most one there that is not itself a trusted proxy. From any other address the header is
ignored, so nobody can choose their own. A header with an entry that is not an address counts as the proxy's own
request.

Tailscale Serve (`tailscale serve`), Caddy and nginx all need it:

- **Tailscale Serve** proxies only to `http://127.0.0.1`, so it connects from there, and sets `X-Forwarded-For`
  to the address the request came from, replacing any the client sent.
- **Caddy**'s `reverse_proxy` sends `X-Forwarded-For` by default.
- **nginx** sends it with `proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;`.
- **In Docker**, a request to a published port reaches the server from the gateway of the container's network, not
  from `127.0.0.1`; `docker network inspect <network>` names it as `Gateway`. Trust that address.
  From a proxy in a container of its own it comes from that container; trust the network they share.

## The first admin

There is no open registration. With `ELEA_PUBLIC_URL` set, print an admin invitation link with the same environment
as the server; it works while the server runs:

```sh
elea-server invite-admin                              # beside the binary
docker exec <container> elea-server invite-admin      # in the Docker image
```

Open the link within seven days and choose a username and password. Further people are invited from the admin
settings of the web app.

## Sign-in with an OIDC provider

People can sign in with an account at an OpenID Connect provider such as Authentik or Pocket ID. It needs
`ELEA_PUBLIC_URL`; the Sign-in page of administration shows the redirect URI,
`<ELEA_PUBLIC_URL>/api/auth/oidc/callback`.

1. At the provider, create an application for Elea as a confidential client with that redirect URI.
   - **Authentik:** an OAuth2/OpenID provider of client type *Confidential* with a signing key (Elea refuses tokens
     signed with the client secret), and an application using it. The issuer URL is
     `https://<authentik>/application/o/<application slug>/`.
   - **Pocket ID:** a new OIDC client, not a public one. The issuer URL is the address of Pocket ID.
2. In Elea, add the provider under Admin → Settings with a name for the button, the issuer URL, client ID and
   client secret.
3. Each person connects their account on their account page, or accepts an invitation with the provider. Nobody gets
   an account by signing in at the provider alone.

Connecting a provider, adding a passkey or setting a first password first asks the person to confirm it is them: with
their password, one of their passkeys, or by signing in again at a provider their account is connected to.

The desktop app signs in with a password, or through the browser with any way the person has: it opens a page of
the web app, where they sign in, confirm it is them and allow the app.

## Moving in from Google Photos

1. At [takeout.google.com](https://takeout.google.com), deselect all, select only Google Photos with all albums, and
   export once as `.zip` with the largest size. Google sends a link when the export is ready.
2. Download every part and leave them packed.
3. In the web app, open Import in the menu of your account and choose all parts at once. Elea shows what is in them
   and imports only once you agree. Until then the server needs free space for the whole export. If that is too much,
   import one part after the other within 90 days, and leave their names as they are.

Parts already on the server's disk need no upload; see `ELEA_IMPORT_DIR` in the [configuration](#configuration). Old
disks, ZIP archives of folders and iCloud exports come in the same way. An import can be taken back for 90 days.

## Smart search

Smart search finds photos by what they show, from a text in any language. It is on unless an admin turns it off on
the Smart search page of administration. Its model, SigLIP 2 (about 590 MB), is not in the image: on first use the
server downloads it into `<ELEA_DERIVED_DIR>/models`, checks each file's SHA-256, and then indexes every photo's
thumbnail in the background. The admin page shows how far both have come.

A server without internet takes the files from a directory instead; get them from the release
`models-siglip2-b16-v1` of this project elsewhere and copy them over:

```sh
elea-server import-models /media/usb                          # beside the binary
docker exec <container> elea-server import-models /import     # in the Docker image, with the directory mounted
```

A running server takes the files at its next start, or when an admin chooses "Download the model" on the Smart
search page, which finds them in place.

The model runs in `elea-ml`, a process of its own, so a crash does not take the server along. It takes about 350 MB of
memory while indexing and about 1 GB with the text tower for searching loaded as well. The image tower is unloaded
after a minute without work, the text tower after five, and the process ends after ten.

## Text in photos

The server reads the text in photos, so a receipt, a sign or a screenshot is found by the words in it, and the text can
be selected and copied in the web app, on Android and on the desktop. It is on unless an admin turns it off on the Text
in photos page of administration. Nothing leaves the server. The models are PP-OCRv6 by PaddlePaddle (23 MB, Apache
License 2.0), which the server downloads from their publisher at Hugging Face on first use and checks by SHA-256.

They read print in the languages written in Latin letters, German umlauts and ß included, and in Chinese and Japanese:
receipts, letters, screens and signs, also turned, slanted or on a curve. Handwriting works now and then, old German
handwriting and ornamental lettering hardly ever. Photos are read in the background, the newest first; `elea-ml` takes
about 400 MB of memory meanwhile. Videos are left out.

A server without internet, or with a mirror as `ELEA_MODELS_URL`, needs the files under the names the server stores
them by; `elea-server import-models` takes them from a directory as above:

| File | From `https://huggingface.co/PaddlePaddle/` |
|---|---|
| `PP-OCRv6_tiny_det.onnx` | `PP-OCRv6_tiny_det_onnx/resolve/2ba1506c0380b8f0b03dd142459aac66d4421f6c/inference.onnx` |
| `PP-OCRv6_small_rec.onnx` | `PP-OCRv6_small_rec_onnx/resolve/b8f84f0b80c529de40b4fbb3544b84fa7233a513/inference.onnx` |
| `PP-OCRv6_small_rec.yml` | `PP-OCRv6_small_rec_onnx/resolve/b8f84f0b80c529de40b4fbb3544b84fa7233a513/inference.yml` |

Members of a library see the text of all its photos, also what a crop cut away, by searching for it. Album links and
those an album is shared with get no text. On the same page an admin can delete all text; database snapshots made before
still hold it until they are replaced, after 14 nights.

## Faces

Elea can find the faces in photos and group them into people, who can be named, corrected and searched for. It is off
until an admin turns it on on the Faces page of administration. The models are InsightFace's `buffalo_l`, whose
[licence](https://github.com/deepinsight/insightface#license) allows **non-commercial research only**: the admin
accepts it in the same step. This project neither contains nor publishes them; the server downloads `buffalo_l.zip`
(289 MB) from InsightFace's own release on GitHub and checks its SHA-256. `ELEA_MODELS_URL` does not apply to it.

A server without internet takes `buffalo_l.zip`, or `det_10g.onnx` and `w600k_r50.onnx` from it, with
`elea-server import-models` as above. Importing them turns nothing on.

Photos are looked at in the background, the newest first; `elea-ml` takes about 650 MB of memory meanwhile. Videos are
left out. Photos and faces never leave the server, and album links show no people. On the same page an admin can delete
everything the models found; database snapshots made before still hold it until they are replaced, after 14 nights.

## Subject selection

Elea can find the subject of a photo, a person, an animal or a thing, for an edit of just that or of what is around it.
It finds the sky in the same way, and the single persons of a group. All of it is off until an admin turns it on on the
Subject selection page of administration. The model for the subject is
[BiRefNet lite](https://github.com/ZhengPeng7/BiRefNet) by Peng Zheng, under the MIT licence; some of the pictures it
was trained with are released for research or non-commercial use only, in which its author sees no restriction for the
use of the model. The server downloads it (224 MB) from its release on GitHub, or from `ELEA_MODELS_URL`, checks its
SHA-256 and rebuilds it to a form that needs far less memory.

A server without internet takes `BiRefNet-general-bb_swin_v1_tiny-epoch_232.onnx` from
`https://github.com/ZhengPeng7/BiRefNet/releases/download/v1/` with `elea-server import-models` as above.

The sky is found with two more models, which the same page turns on. They take 272 MB, which the server downloads from
Hugging Face, or from `ELEA_MODELS_URL`, and checks by SHA-256:

- [EoMT small](https://github.com/tue-mps/eomt) by the Mobile Perception Systems Lab of TU Eindhoven, MIT licence. It was
  trained with COCO, photos from Flickr under Creative Commons licences, some of them for non-commercial use only.
- The [sky segmentation model](https://github.com/xiongzhu666/Sky-Segmentation-and-Post-processing) by xiongzhu666, MIT
  licence. **Its author does not say which pictures it was trained with.**

A server that found subjects before there was the sky downloads them only when an admin says so there, and finds
subjects as before until then. All apps offer the sky but the one for iOS, which shows such photos as the server draws
them. Without internet, `elea-server import-models` takes both files at once, which are to have these names, as on a
mirror:

| File | From `https://huggingface.co/` |
|---|---|
| `coco_panoptic_eomt_small_640_2x.safetensors` | `tue-mps/coco_panoptic_eomt_small_640_2x/resolve/10f5326794a8ce7e0e975791033ae1c13aec3767/model.safetensors` |
| `skyseg.onnx` | `JianyuanWang/skyseg/resolve/3ba8c6df1d9ba9ff26f637c7ba9568ac11a9aa7f/skyseg.onnx` |

EoMT also finds the persons, so a server with the models for the sky needs nothing else for them. **It tells persons
apart and recognises nobody:** it says where in a photo somebody is, compares no faces and is independent of
[Faces](#faces). The web app and the Android app offer it; the others show such photos as the server draws them.

Nothing runs in the background: the server looks at a photo when somebody asks for one of these while editing, which
takes some seconds, and keeps the answer. `elea-ml` needs 1.5 GB of free memory for a subject and 600 MB for the sky or
persons. With less it says so and does not try. Turning it off changes no photo that was edited with it.

## Maintenance

```sh
elea-server verify               # checks every original against its SHA-256 and the secret key; works beside a running server
elea-server restore <snapshot>   # restores a snapshot into an empty data directory; the server must be stopped
elea-server check-storage        # tries out whether originals can be kept in their directory; works beside a running server
elea-server export --library personal:anna /mnt/export   # a readable copy in folders by year and month; also on the account page
```

Backups, and restoring from them: [docs/backup.md](docs/backup.md).

## Map

The web, Android and desktop apps show places on a map that the server draws itself, from the vector tiles of
[OpenFreeMap](https://openfreemap.org). It fetches them from `tiles.openfreemap.org` for signed-in users only, so
OpenFreeMap never sees a user's address or which areas they look at; it needs outbound HTTPS to that host. Vector tiles
and drawn ones are kept in `<ELEA_DERIVED_DIR>/map-tiles`, up to 256 MiB, the least recently shown going first, and
replaced when OpenFreeMap has a new edition, which the server asks for once a day.

The tiles are © [OpenMapTiles](https://openmaptiles.org), their data ©
[OpenStreetMap](https://www.openstreetmap.org/copyright) contributors, available under the ODbL. Thanks to OpenFreeMap,
which offers them for free and without a key.

## Licence

The server (`crates/server`) is licensed under the GNU AGPL 3.0, everything else under the GNU GPL 3.0. The texts
are in [LICENSES](LICENSES).

Third-party material and its licences are listed in [NOTICE](NOTICE).

The places the server names photos after come from [GeoNames](https://www.geonames.org), licensed under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). `crates/server/data/places.bin` holds its populated places
of 500 or more people (`cities500`) with their first-level regions (`admin1CodesASCII`) and their German and English
names (`alternateNamesV2`), as downloaded on 2026-12-24 from `https://download.geonames.org/export/dump/`, without
sections of cities and places that no longer exist; `scripts/places-dataset.py` builds it again from the current dump.

The typeface is [Fira Sans](https://github.com/mozilla/Fira), copyright 2012-2015 The Mozilla Foundation and
Telefonica S.A., licensed under the [SIL Open Font License 1.1](apps/linux/fonts/OFL.txt). The web app bundles its
latin and latin-ext subsets from `@fontsource/fira-sans`; the desktop app bundles the font files of Google Fonts
(version 4.203) from `apps/linux/fonts`, with the licence beside them.
