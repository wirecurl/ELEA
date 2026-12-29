# Backup and restore

Everything Elea cannot rebuild lives in its data directory (`ELEA_DATA_DIR`, `/data` in the Docker image). A backup
is a copy of that directory, taken after the nightly database snapshot.

- Something went wrong in the library and the server is fine: [go back to a snapshot](#going-back-to-a-snapshot).
- The disk or the server is gone: [restore the backup](#restoring) on a new one.
- An update went wrong: [return to the older Elea](#returning-to-an-older-elea).

## What to back up

| In the data directory | Back up | |
|---|---|---|
| `originals/` | yes | The originals, named by SHA-256. A file never changes once written. |
| `guests/` | yes | What guests sent through links and nobody decided about yet. Without it these files are lost and Elea forgets them; the library misses nothing. |
| `snapshots/` | yes | Consistent copies of the database, `elea-<UTC time>.sqlite`; the last 14 are kept. One made before going back ends in `-before-restore.sqlite`, one made before an update in `-before-update.sqlite`. |
| `secret.key` | yes | Opens the stored Immich API keys and secrets of sign-in providers; there is none before the first is stored. If `ELEA_SECRET_KEY_FILE` points elsewhere, back that file up separately. |
| `elea.sqlite`, `elea.sqlite-wal`, `elea.sqlite-shm` | no | The live database. A copy taken while the server writes may be inconsistent; restores use the snapshots. |
| `elea.lock`, `tmp/`, `uploads/`, `imports/` | no | The running server's lock, uploads in progress and the archives of imports that are not over; a client resumes or repeats an upload whose part is lost. |

The derived directory (`ELEA_DERIVED_DIR`) holds thumbnails, previews, transcodes and other pictures made of the
originals. They are made again from these, so they need no backup.

What users said about people in the photos, such as their names, is in the database and so in every snapshot, together
with the faces the models found. After an admin deleted those, snapshots and backups made before still hold them.

## Snapshots

Every night at `ELEA_NIGHTLY_AT` (03:00 by default, in the server's time zone) the server writes a snapshot with
SQLite's online backup, which does not interrupt it, unless *Nightly database snapshots* is turned off on the Backups
page of administration. Admins can list snapshots and make one right away with `GET` and `POST /api/admin/snapshots`.
When a snapshot fails, or there was none for two days, every admin sees it at the bell of the web app and
the desktop app.

Before a newer Elea changes the database for the first time, it writes a snapshot too, whichever of its commands comes
first and whether or not the nightly ones are on. If that is not possible, or the update fails or is interrupted, the
database stays as it was and the older Elea still starts with it. Every start tries again and replaces the snapshot of
the attempt before, so a server that restarts for ever keeps one and all the nightly ones. An update needs the size of
the database and 1 GiB free.

Run the file backup after the snapshot and within a day of it, for example an hour later. A snapshot only refers to
originals that existed when it was written, and an original that is deleted for good stays on disk for a day after
that, so such a file backup holds every original the snapshot needs. Changes made after the snapshot are not in it.

The Backups page also says when the last snapshot was made and whether the originals the server read are intact.
Snapshots are on the same disk as the photos: they undo a mistake, but only a copy elsewhere survives a broken disk.

## Going back to a snapshot

*Go back…* beside a snapshot on the Backups page makes the library as it was then, for everybody. The dialog says
first what that changes, and the admin confirms with their password, a passkey or their sign-in provider. The server
keeps running; stopped in the middle, it has either the old state or the new one.

- **A snapshot of the present is made first**, so going back can be undone the same way. The list says which it is.
- **As in the snapshot:** which photos there are, captions, favourites, stars, keywords, corrections, edits with their
  history, presets, albums, people and the trash. The time until photos in the trash are deleted starts again.
- **The shared library** has the members it had: somebody who left since is in it again and sees its photos, somebody
  who joined since is out. The dialog names them.
- **As now:** accounts, passwords, sessions, devices, invitations, settings, imports and uploads in progress.
- **Photos that arrived since stay**, and whoever added them finds them in a new album. Names given to people in them
  have to be given again. Photos that were already deleted when the snapshot was made go to the trash.
- **What guests sent** and nobody decided about yet waits as it does now. What was taken in since stays like any other
  photo that arrived since, and does not wait again.
- **No original is deleted.** Photos whose files were deleted for good since cannot come back from here; the dialog
  counts them. The devices that sent them are signed out, and send them again after signing in if they still have them.
- **Album links** made since end, and so do those that would show more than they do now.
- **Shared albums** are shared with whom they are shared with now, and hold what those people have added by now. Nobody
  gets back into an album; where one would show somebody a photo they do not see in it today, sharing it with them ends.
- **Smart albums** have the criteria they had. What they show depends on everything that goes back, so sharing them and
  their links end; share them again afterwards.
- **Apps** read the library anew, and what waited in them is sent as before.

## Backing up with rsync

Each run writes a dated copy. Files that have not changed are hard links into the previous copy, so each day only
takes the space of what is new, and every copy is complete on its own. The first run warns that `latest` does not
exist yet.

```sh
#!/bin/sh
set -eu
data=/srv/elea/data
backups=/backup/elea
today=$(date +%F)
mkdir -p "$backups"
rsync -a --delete --link-dest="$backups/latest" \
  --exclude=/elea.sqlite --exclude=/elea.sqlite-wal --exclude=/elea.sqlite-shm \
  --exclude=/elea.lock --exclude=/tmp/ --exclude=/uploads/ --exclude=/imports/ \
  "$data/" "$backups/$today/"
ln -sfn "$today" "$backups/latest"
```

Delete old dated copies whenever you like. Keep at least one copy on another machine.

## Backing up with restic

The same files, with versions and retention handled by restic:

```sh
restic -r /backup/elea-restic backup /srv/elea/data \
  --exclude='/srv/elea/data/elea.sqlite*' --exclude=/srv/elea/data/elea.lock --exclude=/srv/elea/data/tmp \
  --exclude=/srv/elea/data/uploads --exclude=/srv/elea/data/imports
restic -r /backup/elea-restic forget --keep-daily 14 --keep-weekly 8 --prune
```

To restore, `restic -r /backup/elea-restic restore latest --target /restore` writes the files to
`/restore/srv/elea/data/`. Copy them from there into the data directory.

## Restoring

Restore on the same machine after a loss, or on a new one, onto a server nobody has an account on. Every original the
snapshot refers to is read and compared with its SHA-256 before anything changes. The accounts are those of the
backup, but nobody is signed in: everybody signs in again, on their devices too, which then send what is missing.
Open invitations and album links of the backup end. The shared library and shared albums have the members they had then:
if you took somebody out since, do it again.

In the browser, with the server running:

1. Copy `originals/`, `snapshots/` and, if there is one, `secret.key` from the backup into the data directory, for
   example `rsync -a /backup/elea/latest/ /srv/elea/data/` with a backup made as above. Leave out `elea.sqlite*`: the
   server has them open. It must be able to read and write the files.
2. Open the link `elea-server invite-admin` prints and choose *I have a backup*.
3. Pick a snapshot and restore it. If files are missing or damaged, copy them from an older backup and start again,
   or restore without them: their photos then show no picture until the file is back.

On the command line, with the server stopped:

1. Copy the backup into the data directory as above. The directory must otherwise be empty, or hold only what a
   freshly started server created before anyone signed in.
2. Restore the newest snapshot, with the same environment the server uses:

   ```sh
   elea-server restore /srv/elea/data/snapshots/elea-20261222T030000Z.sqlite
   ```

   The command refuses to run while a server uses the data directory. It also refuses a damaged snapshot and one
   written by a newer Elea; a snapshot from an older Elea is migrated. It then reads every original the snapshot
   refers to and prints its progress. If originals are missing or damaged, it lists them and changes nothing: copy
   them back from an older backup and run it again. Finally it warns about Immich API keys and secrets of sign-in
   providers that the secret key cannot open.
3. Start the server. Thumbnails and previews are rebuilt as they are needed.

`elea-server verify` runs the same checks against the live database, and works while the server runs.

## Returning to an older Elea

An older Elea refuses a database that a newer one updated. It takes the snapshot from before the update:

1. Stop the server and move `elea.sqlite`, `elea.sqlite-wal` and `elea.sqlite-shm` out of the data directory. Leave
   everything else where it is.
2. With the older Elea, restore the snapshot as [above](#restoring) on the command line, and start the server:

   ```sh
   elea-server restore /srv/elea/data/snapshots/elea-20261222T030000Z-before-update.sqlite
   ```

What was changed since the update is gone from the library, and everybody signs in again. Their devices then send the
photos that are missing; anything else that was added since has to be added again, though its originals are still on the
disk. Like any other, the snapshot goes once there are 14 newer ones.

## Docker

With the compose file from the README, `/data` is the volume `data`, which Compose names `<project>_data`, e.g.
`elea_data`. To back it up, run the rsync script as root on the volume's directory on the host
(`docker volume inspect --format '{{ .Mountpoint }}' elea_data`). Alternatively, mount a host directory at `/data`
and back that up; it must be writable for UID 10001.

To restore in the browser, run only the second of these commands, then follow the steps above. Without a browser:

```sh
docker compose stop elea
docker run --rm -v elea_data:/data -v /backup/elea/latest:/backup:ro alpine \
  sh -c 'cp -a /backup/. /data/ && chown -R 10001:10001 /data'
docker compose run --rm elea restore /data/snapshots/elea-20261222T030000Z.sqlite
docker compose start elea
docker compose exec elea elea-server verify
```

To return to an older Elea after an update:

```sh
docker compose stop elea
docker compose run --rm --entrypoint sh elea -c 'mkdir /data/updated && mv /data/elea.sqlite* /data/updated/'
# Name the older image in compose.yml, then:
docker compose run --rm elea restore /data/snapshots/elea-20261222T030000Z-before-update.sqlite
docker compose up -d elea
```

Delete `/data/updated` once the older Elea works as it should.

`docker compose run` gives the restore the service's volumes and environment, `ELEA_SECRET_KEY_FILE` included. When
nothing else is configured, `docker run --rm -v elea_data:/data ghcr.io/wirecurl/elea:0.1.0 restore …` works as well.

## Taking a library along

Under *Take everything with me* on the account page everybody downloads their own library, and the shared one as a
member: the unchanged originals in folders by year and month, with a small JSON file beside each photo. A photo
edited in Elea comes as its original and as Elea shows it, with crop, light and colour: `IMG_1234.edited.jpg` beside
`IMG_1234.HEIC`. The JSON file holds the settings of the edit with their history, and imported looks are in the
folder `looks` as `.cube` files. A video trimmed in Elea comes the same way: whole, and beside it as
`MVI_1234.trimmed.mp4` the part that Elea shows, in the quality it was recorded in. The JSON file also says when
there is no edited picture or trimmed video, because it is still to be drawn (`pending`) or could not be (`failed`).
The edited picture carries the time, place and camera that Elea shows, corrections included; if they could not be
written into it, the JSON file says `metadataFailed`. The download is made for moving elsewhere or keeping a copy
that needs no Elea, and does not replace a backup: accounts and the trash are not in it, and it cannot be restored.
An admin with a terminal gets the same with `elea-server export`.

The download comes in ZIP files of a chosen size, which can be continued or repeated one by one. They hold the
library as it was when they were prepared: photos edited since are as they were, photos deleted since are left out.
Until the download is deleted, prepared anew or 30 days old, the server keeps a copy of each edited picture for it.
Unpack them all into the same folder and check them there, in the folder that holds `checksums/`:

```sh
sha256sum --check --quiet checksums/*.sha256
```
