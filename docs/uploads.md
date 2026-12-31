# Uploads

How a client adds files to Elea. Each file of an asset (photo, video, the video of a Live Photo, an
edit) is one upload; files of one asset may arrive in any order and are grouped by the device's
local id. A motion photo of an Android camera, which holds its video itself, is one upload as
`photo`; the server finds the video inside. The OpenAPI document at `/api/openapi.json` has every
field and error code.

All requests need a session cookie (web) or a device token (`Authorization: Bearer`, apps). The
device is always taken from the token, never from a header.

## Facts about the file

Both upload paths take the same request headers:

| Header               | Required | Value                                                                                  |
| -------------------- | -------- | -------------------------------------------------------------------------------------- |
| `Elea-Resource-Role` | yes      | What the file is to its asset, e.g. `photo`, `video`, `pairedVideo`, `fullSizePhoto`.  |
| `Elea-Local-Id`      | no       | The asset's id on the device, 1 to 512 visible ASCII characters. Needs a device token. |
| `Elea-Cloud-Id`      | no       | The asset's id in the user's cloud library.                                            |
| `Elea-Filename`      | no       | The file name, percent-encoded UTF-8.                                                  |
| `Elea-Created`       | no       | When the device created the file, RFC 3339.                                            |
| `Elea-Camera-Photo`  | no       | `?1` when the device's camera took it, `?0` when not.                                  |
| `Elea-Library`       | no       | `personal` or `shared`: where a new asset goes, whatever the contribution rules say.   |

The roles are those of `PHAssetResourceType` in camelCase; the full list is `ResourceRole` in the
OpenAPI document. Clients map their platform's names to these. A file in a role other than `photo`
or `video` needs `Elea-Local-Id`, or the server cannot tell which asset it belongs to
(`asset_key_required`). Each header appears at most once; a malformed one is `400
invalid_upload_header`, before any byte of the body is read.

Without `Elea-Library` the user's contribution rules choose the library. `shared` is refused for
who is not a member of a shared library (`shared_library_not_found`, `not_a_member`). A file of an
asset that is there already, or one that joins it, stays in the library of that asset.

## Before uploading

`POST /api/uploads/check` with up to 200 files:

```json
{ "items": [{ "localId": "L1/001", "role": "photo", "sha256": "…" }] }
```

The answer lists each file in the same order with `found`: `sha256` when an asset the user sees has a
file with these bytes, else `key` when one has a file of this role under the device's local id
(device tokens only), `null` otherwise. Skip the files that are found; one found by its `key` has other
bytes if a hash was sent, so an edit that changed goes up. If none was sent, `sha256` beside `found` is
that of the file the server holds: by it an app knows a file it did not read, such as one iOS sent while
the app was closed. A file whose original is missing or damaged on the server's disk counts as not
found, so that a client sends it again; one found by its `key` then has no `sha256`.

`deleted` is `true` when nothing is found and the user deleted a file with these bytes for good. An
automatic backup leaves such a file out, tells the user so and never counts it as backed up: the
server does not have it. Uploading it, because the user asked for it, works as always and makes the
server forget the deletion. A client that does not know the field uploads the file, and it is back.

## Before removing a file

The check above is no proof that a file is safe: it also finds what is in the trash. A client that
wants to remove its own copy asks `POST /api/uploads/confirm` with up to 200 hashes of the files as
they are now:

```json
{ "sha256": ["…", "…"] }
```

`stored` in the answer holds those of them that an asset the user sees has as a file, outside the
trash and with its photo or video there, whose original is on the server's disk in its full size
and in which the monthly check of the originals found nothing wrong. Keep every other file.

## Plain upload

`POST /api/uploads` with the file as the raw body (not multipart) and the headers above. Any
`Content-Type` is accepted; a `Content-Encoding` other than `identity` is refused (`415`).

The answer is `{ "assetId", "outcome" }`:

- `201`, `created`: the file is the first of a new asset.
- `200`, `extended`: the file was added to an existing asset.
- `200`, `alreadyPresent`: an asset the user sees already has these bytes.

A file larger than the server's limit (`ELEA_MAX_UPLOAD_BYTES`, 50 GiB by default) is `413
payload_too_large`, at once when `Content-Length` says so. A file that is no photo or video the
server reads is `415 unsupported_media`. In the role `sidecar` the server takes XMP of up to 8 MiB
and nothing else, with the same errors, and gives the asset the stars, keywords and caption in it
unless a user decided otherwise. A connection that drops loses the upload; use the resumable
path for large files.

When the server is running out of disk space, every upload is `507 insufficient_storage` with a
`Retry-After`, before the body is read when the length tells. Nothing is wrong with the file: keep
it in the queue and try again later. Of a resumable upload the server keeps what arrived, and one
whose bytes are all there can still be finished.

## Resumable upload

The server implements [Resumable Uploads for HTTP][draft] in the wire format of draft 16:
`Upload-Complete`, `Upload-Offset`, `Upload-Length`, `Upload-Limit` and
`Content-Type: application/partial-upload` for appends. `Upload-Draft-Interop-Version` is ignored.

The server cannot send `104 Upload Resumption Supported` (its HTTP stack cannot send interim
responses), so a client that sends the whole file in the creating request has nothing to resume
from when it drops. Create the upload first, then append:

1. **Create:** `POST /api/uploads` with the fact headers, `Upload-Complete: ?0`, `Upload-Length`
   when known, and an empty body (or a first part). The answer is `201` with `Location`
   (`/api/uploads/{id}`), `Upload-Offset` and `Upload-Limit` (`max-size`, `max-age=86400`).
2. **Append:** `PATCH /api/uploads/{id}` with `Upload-Offset` (the bytes the server holds),
   `Upload-Complete` (`?1` for the last part), `Content-Type: application/partial-upload` and the
   bytes. A part that is not the last is answered `204` with the new `Upload-Offset`.
3. **Finish:** the last part is answered like a plain upload, `201` or `200` with
   `{ "assetId", "outcome" }` and `Upload-Complete: ?1`.

After an interruption, `HEAD /api/uploads/{id}` answers `204` with `Upload-Offset`,
`Upload-Complete` and `Upload-Length`; continue from that offset. Bytes of an append that broke off
are kept. An append from a wrong offset is `409` with a problem body of type
`…#mismatching-upload-offset` and the server's `expected-offset`. `Upload-Length` values that
disagree with each other or with the bytes are `400` of type `…#inconsistent-upload-length`.

If the answer to the last part is lost, send `PATCH` again with the final offset,
`Upload-Complete: ?1` and an empty body: it repeats the answer.

`DELETE /api/uploads/{id}` cancels an upload (`204`). `OPTIONS /api/uploads` needs no sign-in and
answers with `Upload-Limit`.

Rules:

- An upload belongs to the user and device that created it (to the user's web sessions when
  created with a cookie); anyone else gets `404 upload_not_found`.
- An upload expires a day after its last request, finished or not, and is then `404`.
- The newest request for an upload wins: a `HEAD`, `PATCH` or `DELETE` stops a request still
  writing to it, which ends with `409 upload_superseded`.
- The size limit holds across all appends; an upload that grows beyond it is removed (`413`).
- A last part whose file cannot be imported ends the upload with the import's error and
  `Upload-Complete: ?1`; upload it again as a new file.

`POST /api/uploads` with `Upload-Complete: ?1` and the whole file is a plain upload that answers
with `Upload-Complete: ?1`; it cannot be resumed.

[draft]: https://datatracker.ietf.org/doc/draft-ietf-httpbis-resumable-upload/

## Guests

A link that lets guests add takes files at `/api/public/links/{token}`, without an account but with the cookie of the
link's password if it has one. `adding` in `GET /api/public/links/{token}` is set while it does.

1. `POST …/batches` with `{ "name": "Mia" }` answers `{ "id" }`, for all files sent in one go.
2. `POST …/batches/{batch}/files` creates a file as above, with `Elea-Filename`, optionally `Elea-Created` (when the
   file was last changed) and always `Upload-Length`. No other fact is taken.
3. `PATCH`, `HEAD` and `DELETE` on its `Location` work as above. The file is answered with `201` and `{ "bytes" }`,
   whatever the owner has already.

A file waits a day for its next bytes (`max-age`). `403 adding_not_allowed` means that the link takes nothing any more,
`404 link_not_found` that it is gone, `409 link_full` that the owner has to decide about what is there first, and `429`
with `Retry-After` that too much came from this address. `DELETE` cancels only what did not arrive whole (`409
guest_file_sent`).

## Reporting the backup

An app that backs up by itself says how far it is with `PUT /api/devices/current/backup`, at the start and the end of
each run:

```json
{ "waiting": 12, "failed": 1, "leftOut": 3 }
```

`failed` counts the files the server refused, `leftOut` those the user deleted for good. The user sees it with the
device on the account page. Report also when nothing is waiting: the server tells the user about a device that used to
back up regularly and falls silent.

The answer's `deletedFilesForgottenAt` is when the user last asked to have deleted files backed up again, or `null`.
When it differs from the one the app knew, it checks the files it left out once more.
