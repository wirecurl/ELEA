# Backup and restore

Everything Elea cannot rebuild lives in its data directory (`ELEA_DATA_DIR`, `/data` in the Docker image). A backup
is a copy of that directory, taken after the nightly database snapshot. A restore puts the copy back and makes a
snapshot the database again, after it has checked that every original the snapshot refers to is there.

## What to back up

| In the data directory | Back up | |
|---|---|---|
| `originals/` | yes | The originals, named by SHA-256. A file never changes once written. |
| `snapshots/` | yes | Consistent copies of the database, `elea-<UTC time>.sqlite`; the last 14 are kept. |
| `secret.key` | yes | Opens the stored Immich API keys. If `ELEA_SECRET_KEY_FILE` points elsewhere, back that file up separately. |
| `elea.sqlite`, `elea.sqlite-wal`, `elea.sqlite-shm` | no | The live database. A copy taken while the server writes may be inconsistent; restores use the snapshots. |
| `elea.lock`, `tmp/`, `uploads/` | no | The running server's lock and uploads in progress; a client resumes or repeats an upload whose part is lost. |

The derived directory (`ELEA_DERIVED_DIR`) holds thumbnails, previews and transcodes. They are rebuilt from the
originals, so they need no backup.

What users said about people in the photos, such as their names, is in the database and so in every snapshot, together
with the faces the models found. After an admin deleted those, snapshots and backups made before still hold them.

## Snapshots

Every night at `ELEA_NIGHTLY_AT` (03:00 by default, in the server's time zone) the server writes a snapshot with
SQLite's online backup, which does not interrupt it, unless *Nightly database snapshots* is turned off on the Backups
page of administration. Admins can list snapshots and make one right away with `GET` and `POST /api/admin/snapshots`.
When a snapshot fails, or there was none for two days, every admin sees it at the bell of the web app and
the desktop app.

Run the file backup after the snapshot and within a day of it, for example an hour later. A snapshot only refers to
originals that existed when it was written, and an original that is deleted for good stays on disk for a day after
that, so such a file backup holds every original the snapshot needs. Changes made after the snapshot are not in it.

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
  --exclude=/elea.lock --exclude=/tmp/ --exclude=/uploads/ \
  "$data/" "$backups/$today/"
ln -sfn "$today" "$backups/latest"
```

Delete old dated copies whenever you like. Keep at least one copy on another machine.

## Backing up with restic

The same files, with versions and retention handled by restic:

```sh
restic -r /backup/elea-restic backup /srv/elea/data \
  --exclude='/srv/elea/data/elea.sqlite*' --exclude=/srv/elea/data/elea.lock --exclude=/srv/elea/data/tmp \
  --exclude=/srv/elea/data/uploads
restic -r /backup/elea-restic forget --keep-daily 14 --keep-weekly 8 --prune
```

To restore, `restic -r /backup/elea-restic restore latest --target /restore` writes the files to
`/restore/srv/elea/data/`. Copy them from there into the data directory.

## Restoring

Restore on the same machine after a loss, or on a new one. Keep the server stopped throughout:

1. Copy the backup into the data directory, for example `rsync -a /backup/elea/latest/ /srv/elea/data/`. The data
   directory must otherwise be empty, or hold only what a freshly started server created before anyone signed in.
2. Restore the newest snapshot, with the same environment the server uses:

   ```sh
   elea-server restore /srv/elea/data/snapshots/elea-20261222T030000Z.sqlite
   ```

   The command refuses to run while a server uses the data directory. It also refuses a damaged snapshot and one
   written by a newer Elea; a snapshot from an older Elea is migrated. It then reads every original the snapshot
   refers to and prints its progress. If originals are missing or damaged, it lists them and changes nothing: copy
   them back from an older backup and run it again. Finally it warns about Immich API keys that the secret key cannot
   open.
3. Start the server. Thumbnails and previews are rebuilt as they are needed.

`elea-server verify` runs the same checks against the live database, and works while the server runs.

## Docker

With the compose file from the README, `/data` is the volume `data`, which Compose names `<project>_data`, e.g.
`elea_data`. To back it up, run the rsync script as root on the volume's directory on the host
(`docker volume inspect --format '{{ .Mountpoint }}' elea_data`). Alternatively, mount a host directory at `/data`
and back that up; it must be writable for UID 10001.

To restore:

```sh
docker compose stop elea
docker run --rm -v elea_data:/data -v /backup/elea/latest:/backup:ro alpine \
  sh -c 'cp -a /backup/. /data/ && chown -R 10001:10001 /data'
docker compose run --rm elea restore /data/snapshots/elea-20261222T030000Z.sqlite
docker compose start elea
docker compose exec elea elea-server verify
```

`docker compose run` gives the restore the service's volumes and environment, `ELEA_SECRET_KEY_FILE` included. Plain
`docker run --rm -v elea_data:/data elea:dev restore …` works as well when nothing else is configured.
