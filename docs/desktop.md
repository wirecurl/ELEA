# Desktop app

The desktop app (`apps/linux`) came over from Elea's predecessor, a native desktop client for Immich. It reads an
Immich account today; Elea's server becomes its second backend. Linux comes first.

Goal: a library of 100,000 assets and more that opens instantly, scrolls and zooms without a dropped frame, works
offline from a local copy and never loses a change.

## Architecture

```
                 Immich server (HTTPS, API key)
                               │
  ┌────────────────────────────▼─────────────────────────────┐
  │ crates/library (Rust)                                    │
  │  sync · store (SQLite, WAL) · media cache · changes ·    │
  │  search                                                  │
  │ crates/immich: typed API client, read-only guard         │
  └──────────────┬───────────────────────────────────────────┘
                 │ crates/bridge (cxx)
  ┌──────────────▼───────────────┐
  │ apps/linux: Qt 6 Quick       │
  │ timeline item in C++, QML    │
  └──────────────────────────────┘
```

- **Offline first.** The UI reads only the local store. Sync updates the store in the background and the UI
  reacts to change events.
- **One writer.** The library owns the store and the caches; all changes go through it.
- **In process.** The library runs inside the app on its own threads.
- **`cxx`, not `cxx-qt`.** The app's models and the timeline are C++ anyway, so the bridge only moves plain data.
  A thin `cxx` bridge is simpler to build and review than generated QObjects.
- **Files.** The app is named `elea`, so the store and the account live in `~/.local/share/elea`, cached
  thumbnails and previews (which may be deleted) in `~/.cache/elea` and the settings in `~/.config/elea`.

## Server access

- The API key is stored in the Secret Service under `application=elea`, never in a file or a log.
- Requests carry the key in `x-api-key`. User-configured addresses are validated: `https` unless the host is
  local, no redirects to other hosts.
- **Read-only accounts.** An account can be marked read-only. The client then refuses every request that is not
  a `GET` or a search before it is sent, and every action that would change the server is disabled in the UI
  with an explanation.

## Sync

The store mirrors what the account can see: assets with their metadata, albums and their assets, people,
memories and map positions.

- **Refresh by time bucket.** `GET /timeline/buckets` returns the number of assets per month;
  `GET /timeline/bucket` returns one month as compact columns. A refresh refetches months whose count or content
  changed and removes months that disappeared.
- Albums, people and memories are fetched as lists; details (EXIF, faces) on demand, and cached.
- Every refresh is applied in one transaction; a failed refresh leaves the previous state untouched.

## Changes

- Every change (favourite, archive, trash, restore, album edits, description) is written to a persistent queue
  and applied to the store optimistically in the same transaction. The queue is sent in order with retries; a
  permanent failure reverts the local change and shows an error. A refresh applies the changes the server did
  not have when it began again on top, so the store never jumps back.
- "Empty Trash" deletes the assets the user saw in the trash, not what lands there before the change is sent.
- Nothing is deleted permanently except through "Empty Trash" or "Delete Permanently", confirmed by the user. A
  server without a trash deletes trashed assets at its next cleanup; there "Delete" asks first.

## Media

- Placeholders come from the thumbhash and are drawn in the first frame.
- Thumbnails and previews are cached on disk by asset id with a size limit and least-recently-used eviction, and
  decoded off the UI thread in Rust.
- Requests are prioritised by visibility; requests for cells that left the viewport are dropped.
- Originals are downloaded on demand for export.
- Video plays through Qt Multimedia, which cannot send the API key: a server on the loopback interface adds it
  and forwards byte ranges, guarded by a random token.

## Design

Direction "Canvas", structured the way Apple Photos structures a library, without copying its look.

- Photos sit on a dark ground that takes on the colours of what is in view. Generous page margins and space
  between months; the photos themselves sit close together.
- The header names the page and the time span in view. Month headings are large, with place and count below,
  and stay pinned under the header while their month scrolls by.
- Zoom levels: **Years** and **Months** show cards with a key photo, **All Photos** shows every asset in a grid
  that zooms from a mosaic (some photos span two cells) to a dense overview.
- The viewer shows a photo as large as the window allows over a blurred, colour-matched ground, with an info
  panel for date, place, camera and people.
- A frosted dock at the bottom holds the destinations (Photos, Albums, People, Places, Memories) and the zoom;
  the header holds search and selection.
- Its own icon set.

## Timeline

- One continuous, virtualised scene-graph item over the whole library. The layout per zoom level is computed
  from aspect ratios alone, so the scroll position is exact and jumping to a date is instant.
- Zoom levels morph into each other; the photo under the pointer stays in place.
- Thumbnail sizes follow the tile size on screen; textures are created within a per-frame budget.

## Performance targets

Library of 100,000 assets, LAN, mid-range hardware:

| Metric | Target |
|---|---|
| Launch to interactive timeline (warm store) | < 300 ms |
| Scrolling and zooming | no dropped frame at the display rate |
| Placeholder visible | first frame |
| Thumbnail visible after scroll stops | < 100 ms |
| Open a photo full screen | < 150 ms |

A spike of the timeline measured 235 to 239 fps on a 240 Hz display with a real library of 23,000 assets,
including zoom morphs. `elea --bench` measures the timeline of the signed-in library.

## Risks

- Immich API changes between major versions. The client checks `/server/version` and refuses unsupported
  versions with a clear message.
