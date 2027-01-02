# Desktop app

The desktop app (`apps/linux`) came over from Elea's predecessor, a native desktop client for Immich. It signs in
to an Elea server or to Immich; one account at a time. Linux comes first.

Goal: a library of 100,000 assets and more that opens instantly, scrolls and zooms without a dropped frame, works
offline from a local copy and never loses a change.

## Architecture

```
      Elea server (device token)    Immich server (API key)
                    │                         │
  ┌─────────────────▼─────────────────────────▼──────────────┐
  │ crates/library (Rust)                                    │
  │  backend (Elea or Immich) · sync · store (SQLite, WAL) · │
  │  media cache · changes · search                          │
  │ crates/protocol: Elea API types                          │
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

- **Elea.** Signing in sends the username and password once to `POST /api/auth/device`, with the host name as the
  device name and platform `linux`. The device token that comes back is kept; the password is not. Requests carry
  the token as `Authorization: Bearer`.
- **Through the browser.** For a passkey or a provider, the app listens on a random port of `127.0.0.1`, starts an
  app sign-in with that address, a random `state` and a PKCE challenge, and opens the page it gets in the system
  browser, showing the address in case none opens. Only `GET /callback` with the same `state` ends the wait;
  other requests get a refusal and the wait goes on. A code is exchanged at `POST /api/auth/device/code`, an
  `error` ends the sign-in as cancelled. The browser lands on a page of the app saying the tab can be closed. The
  wait ends after ten minutes or with Cancel; the port and the connections to it close with it. Signing out revokes the
  device (`DELETE /api/devices/{id}`) before anything local is removed, so it needs the server; a device the server
  signed out already needs nothing.
- **Signed out by the server.** A `401` at any time (the device was revoked from another client, or the user
  disabled) marks the account as signed out: syncing and sending stop, and the app asks to sign in again with the
  server and username filled in, with the password or through the browser. The local copy and the queued changes stay; signing in again as the same user
  continues with them, signing in as someone else replaces them.
- **After signing out** nothing is kept of what is still on its way. Everything fetched (pages of the sync, members,
  search results, images, tiles, notices) and every answer to a queued change is stored only during the stay of the
  account it was asked for (`Stay`); signing out ends the stay before it clears the store and the caches.
- **Immich.** Requests carry the API key in `x-api-key`.
- The token or key is stored in the Secret Service under `application=elea`, never in a file or a log.
- User-configured addresses are validated: `https` unless the host is local, no redirects to other hosts. A
  certificate that is not trusted, or plain HTTP at an `https` address, is reported as such.
- **Read-only accounts.** An account can be marked read-only. The client then refuses every request that is not
  a `GET` or a search before it is sent, and every action that would change the server is disabled in the UI
  with an explanation.

## Sync

The store mirrors what the account can see.

### Elea

The store holds the users, the user's libraries with their members, stacks, assets with their resources, albums
and album entries, as `GET /api/sync` delivers them (see [Concept](concept.md#sync)).

- Pages of 500 rows. Each page is applied in one transaction: its tombstones, then its rows, then its cursor, so a
  sync that stops goes on from the last page applied. A page may hold no rows and only move the cursor.
- **Resync.** `410 resync_required` starts over without a cursor. The local rows stay until the last page, which
  removes what the pages did not bring again, so the timeline never empties in between.
- **Events.** `GET /api/events` is followed while the account is signed in; each `change` event starts a sync, and
  one asked for while a sync runs runs after it. The stream is opened again whenever it ends, after 2, 4, 8 … up to
  300 seconds while it keeps failing. A `401` ends it and signs the account out.
- Albums count only what the store shows, so their counts, covers and dates are computed locally. Each has an order of
  its own on this computer, by the rule of the [concept](concept.md#order).
- **Stacks** show once, as their key photo or else the earliest photo shown, by the rule of the
  [concept](concept.md#pairs-and-stacks); a part a queued move takes to the other library shows as a stack there.
  Places, memories, favourites, videos, search and the archive do the same with what they show of a stack; albums and
  the trash show every asset. Counts count a stack once.
- **Places.** Each asset brings the place the server found for it, so Places, the map and the info panel work as
  for Immich. The map shows an asset where its place is, since the sync does not carry its exact position. The
  server names the country by its ISO code, which the app names in the user's language through ICU. The store
  update that added the code syncs once from the start.
- **The map's tiles** come from the server (`/api/map/tiles`), which draws them, so no third party learns
  which places the household looks at; when they cannot be had, the map stays blank there.
- **Memories** are those of today, computed from the store by the rule of the [concept](concept.md#implementation),
  so they need no server. One that holds 28 and 29 February names both days. They follow the library filter and the
  change of day; a memory that is open stays the one of its day. The store keeps whether an asset has a capture time;
  the update that added it syncs once from the start.
- **Search** asks the server's smart search for the 250 best matches across both libraries, without the archive.
  While it is turned off or its model is not ready, the app says so and points to the web app's administration.
  The icon in the field narrows it to a collection, stars and keywords, which show as chips below, and each search with
  its filters keeps its own results. What the user changes meanwhile leaves them where it no longer fits. Without a text
  the store answers alone, offline as well, tested against the server with `search-cases.json` and
  `label-cases.json` beside the protocol.
  Stars and keywords are offered once the server says that it searches by them.
- **People** and their faces come with the sync into the store, so the list, a person's photos and who is in a photo need
  no server; only a face never shown before does. Those with a name come first, then those in more photos; the hidden
  ones only on request.

### Immich

The store holds assets with their metadata, albums and their assets, people, memories and map positions.

- **Refresh by time bucket.** `GET /timeline/buckets` returns the number of assets per month;
  `GET /timeline/bucket` returns one month as compact columns. A refresh refetches months whose count or content
  changed and removes months that disappeared.
- Albums, people and memories are fetched as lists; details (EXIF, faces) on demand, and cached.
- Every refresh is applied in one transaction; a failed refresh leaves the previous state untouched.

## Changes

- Every change (favourite, archive, trash, restore, delete for good, album edits, description, key photo, moves
  between the libraries, edits of photos) is written to a persistent queue and applied to the store optimistically in
  the same transaction. The queue is sent in order with retries; a permanent failure reverts the local change and
  shows an error. A refresh applies the changes the server did not have when it began again on top, so the store
  never jumps back.
- **The server's state** of what a change can touch (favourite, archive, trash, library, key photo, what an album
  holds) is kept next to what is shown. Once a change has reached a refresh or was refused, its assets show the server's state with the
  changes still queued on top, so what another device did meanwhile is never hidden. A refused deletion brings back
  the assets as the server has them, without those that are gone there by then.
- **Elea commands.** A change goes to `POST /api/commands` under a UUIDv7 that is stored with the queued change
  before it is first sent, so a retry after a crash or a lost answer is applied once. A change of more than 1,000
  assets is queued as several commands. The server applies a command to all its assets or none: a refusal
  (`409 asset_trashed`, `403 delete_forbidden`, `409 command_conflict` and the like) undoes the change locally and
  says why; it is not sent again. Offline, `5xx` and `429` keep it waiting. A change of several assets that the server
  refuses only for those that are gone or in the trash goes to the others under the same id, which its undo names; the
  app says how many were left out, also when no others are left. So does a style for photos not processed yet. What is to
  be trashed or deleted and gone already is done, without a word. Corrections, which are not queued, leave out the same.
- **Moves.** A move is queued as the kind of library to go to and sent to `POST /api/assets/move`, which has no id
  of its own: sent twice it changes nothing. The app refuses one as a whole that holds something in the trash or added
  to the shared library by someone else. Assets that change the library arrive as a tombstone and a new row; they keep
  their key in the store, and with it their place on screen.
- **Stacks.** From the timeline, archiving, trashing and moving a stack take every photo of it that is shown there;
  a favourite, an album or an export takes only the photo the stack shows as. In the viewer every action takes the one
  photo shown.
- **People.** Who is who is queued as well: names, hidden people, covers, merges, faces given to someone or taken away,
  frames drawn, moved and removed, and two people kept apart. A new person or face gets its id here, so what follows can
  name it before the server knows it. Undoing a merge or an assignment is a change of its own that names the command it
  takes back and carries what the store showed before, so it also works before the server saw either. When the server
  refuses the first, its undo goes with it. The server refuses a frame drawn in a picture that was turned or cropped
  meanwhile; the app takes it back, with what was said about it, and says so. Whether the server looks for faces, and
  what it suggests, is asked of the server and needs it; suggestions a queued change answers are left out.
- "Empty Trash" deletes the assets the user saw in the trash, not what lands there before the change is sent. On
  Elea that is what the user may delete: their own, and in the shared library what they added.
- "Delete" always asks before it puts anything in the trash, as on the web. The question counts every photo that
  goes, those of a stack behind its tile included, and says so when shared photos disappear for the other members.
- Nothing is deleted permanently except through "Empty Trash" or "Delete Permanently", confirmed by the user. A
  server without a trash deletes trashed assets at its next cleanup; there "Delete" says so.

## Media

- Placeholders come from the thumbhash and are drawn in the first frame.
- Thumbnails and previews are cached on disk by asset id with a size limit and least-recently-used eviction, and
  decoded off the UI thread in Rust.
- A cached image belongs to a version of the asset's rendition, taken from its thumbhash, which the server computes
  from every thumbnail it makes. When another file is shown (a RAW instead of its JPEG, a new edit), the version
  changes: the image is fetched again, and the timeline shows the old one until the new one is there.
- The address of a picture carries its version, that of a face the picture and the place it is cut from, so covers,
  faces and the open photo change with an edit from another client, too.
- Requests are prioritised by visibility; requests for cells that left the viewport are dropped.
- Originals are downloaded on demand for export; on Elea the asset's primary resource.
- Video plays through Qt Multimedia, which cannot send the key or token: a server on the loopback interface adds it
  and forwards byte ranges, guarded by a random token. On Elea it asks for `/api/assets/{id}/video` with the codecs
  Qt Multimedia decodes on this computer, first for the light version, then for what plays without one, and waits while
  the server answers `202`, as long as `Retry-After` says, for at most 10 minutes.
- Every start of a video has a local address of its own, and its first answer settles which file that address stands
  for. Later ranges name the tag of that file, so a player never gets bytes of two files when a light version appears
  or is replaced while it reads.
- Of a [trimmed](concept.md#trimming-videos) video the player gets the part once the server has made it, and until then
  the whole, which the app starts and ends where chosen. The address says which of the two it is. When another trim
  arrives, a video that plays goes on at the same picture, or at the start of the part if that picture is gone.
- An export of a trimmed video waits until the server knows of the trim and has made the part, says so and can be
  cancelled. When the app quits, only an export that has to wait is dropped; one that is under way is finished.
- The pictures above the handles of the trim editor are taken by a second, silent player. A video that cannot be
  played here is trimmed without them.
- The still stays until the first frame of the video is drawn, and a spinner shows after half a second. While a light
  version plays, the menu of the controls offers the original, which starts at the same place and holds until the
  viewer closes.
- The map of an Elea account loads its tiles from the same local server, under the same token: the dark ones, with names
  in the language of the app and for the density of the screen, others when the window moves to another screen. Each of
  these kinds is kept apart in the image cache, within the same limit, until the account signs out; Qt keeps none on
  disk and shows none it kept before. A tile seen before shows at once, offline as well, and one older than a day is
  fetched again behind it. On Immich, which serves no tiles, the map asks OpenStreetMap and Qt keeps them.
- The tiles are a map of their own below the one that takes the gestures and holds the pins. So others can take their
  place without moving the map, and those of OpenStreetMap keep 35 % of their colour, which an effect on a single map
  would take from the pins as well.
- A corner of the map names OpenMapTiles and OpenStreetMap, on Immich OpenStreetMap alone, when it opens and opens the
  credits; the names fold up into the icon once the user moves the map.
- A thumbnail that cannot be had is asked for again when the library next changes or the server is back.

## Slideshow

- It works as on the web (see [Concept](concept.md#slideshow)), in the app's own window, which goes full screen for it
  and back to what it was. Leaving full screen with the desktop's own key ends it.
- The next two pictures are decoded in the background at the size of the screen and lie on the graphics card before
  their turn, below what shows; at most five are held. None is added while one fades in, so that no frame is late.
- A picture the server does not give is taken from the cache, the thumbnail if need be. After three such it asks only
  the cache, and the server once a minute whether it is there again.
- A photo the user may no longer see goes at once, without waiting for the next to be there.
- While it plays, it asks the desktop through `org.freedesktop.ScreenSaver` on the session bus to keep the screen on.
  Without that service the screen turns off as always.

## Comparing photos

What it does and its rules are in [concept.md](concept.md#comparing-photos); `K` starts it. The rules for arranging,
zooming, taking out and full size are tested with the cases of the web app in `crates/protocol/comparison-cases.json`.

- **Pictures.** Each photo is drawn from the server's preview, or offline from what is kept, and a note says so. It comes
  in full size once the screen shows more pixels than that has, and stays until all of the photo shows again, so neither
  moving nor zooming decodes anything.
- **Memory.** All pictures together take the smaller of 800 MB and an eighth of the computer's memory. The photo with
  the focus has its full size in any case, then those that had it last, then the others in their order. The rest keep
  the preview and say so; choosing one brings its full size. The store knows the size of each photo before it is loaded;
  one it does not know counts as 50 megapixels.
- **Graphics card.** The photos share a budget of 512 MB and get 8 tiles with each frame, by the rules of the viewer
  under [Design](#design).
  Measured with twelve photos of 12 and of 48 megapixels: at most 8 tiles and 8.5 MB a frame, 209 MB of tiles and about
  250 draw calls. A dedicated card keeps 240 frames a second at 3840 x 2160 through zooming, moving and taking out,
  integrated graphics 60 at 1920 x 1080.
- **Similar ones** are asked for at `GET /api/assets/{id}/nearby`. The app has no rule of its own for them. What the
  store does not show, such as a photo that is not synchronised yet, is left out.

## Libraries

On an Elea server the user has a personal library and may be a member of the shared library.

- Timelines show both by default. With a shared library the header of the photos offers **Both Libraries**, **Personal
  Library** and **Shared Library**. The choice holds for the session, also in People, Places, Memories and the other
  timelines, whose header has a lit icon for it only while a library is left out. An album and a person show all they
  hold.
- Favourites leave out the archive, as on the server. On an Immich account they hold archived photos, as Immich
  shows them.
- Both together show a personal asset once: a view leaves it out while it shows an asset of the shared library that
  holds a file with the same SHA-256 as the personal asset's primary resource. So a personal favourite stays among
  the favourites when the shared asset is none, and a place keeps the personal asset when the other is elsewhere.
- The info panel names the library and, in the shared library, who added the asset.
- **Move to Library** in the selection bar, the context menu and the viewer (key `M`) moves assets to the shared
  library and back; the message that follows takes it back. What someone else added stays, and the menu says why.

## Shared library

The account menu of an Elea account opens a page for the [shared library](concept.md#libraries): create it, rename
it, invite people, join or decline, choose which new photos are shared on their own, and leave it with a copy of
everything or of what the user added. The last member dissolves it and keeps everything.

- **Not queued.** These changes need the server; offline the app says so and keeps nothing for later. The library
  reports a change as done once a refresh that began after it has ended, so the page shows it at once, or after five
  seconds.
- **Outside the sync.** Name and members come with the sync and show offline. Open invitations and the user's rules
  are fetched with each refresh and held in memory, like the notices below. The server announces both with a
  `change` event, so another client's edit shows by itself.
- **An open invitation** shows as a message with a way to the page, once per start of the app, and as a badge on the
  account button until it is answered.

## Shared and smart albums

Albums somebody shares with the user and albums that fill themselves stand among the others, and say whose they are,
with how many people they are shared, and that they are smart (see [Concept](concept.md#shared-albums)).

- **Beside the sync.** The sync does not bring them, so the list is read with each refresh and an album when it is
  opened, in pages, and again whenever the server tells of a change. Those opened before are read again once the list
  says that something in them changed. The list and what was read are kept for offline; an album never opened says there
  that it is not loaded yet.
- **In tables of their own,** `online_albums` and `online_entries`, so a photo of somebody else never is an asset: no
  timeline, search, place, person or count finds it. Its key is from 2^52 on, above those of all assets and still exact
  as a number in QML.
- **What the album alone leads to** shows when it was taken and who added it, never where or with what. The owner and who
  added it can take it out, and its original can be exported while the album allows downloads; nothing else is offered.
  A photo that is in one of the user's libraries as well is an ordinary one.
  Turning several or giving them a look leaves those of others out and says how many.
- **Undo** follows adding and taking out, for as long as the message shows. On Elea it names the commands, so what others
  added comes back as theirs; on Immich, which knows no undo, it is the opposite change.
- **The cover** of the user's own albums is chosen from the menu of a photo, also one of somebody else, and left to the
  server again there. It waits in the queue like other changes and shows meanwhile.
- **Making, renaming and deleting** an album of the user waits in the queue as well, so a new one can be filled at once.
  A refused one takes the changes queued after it along. Deleting asks first; the photos stay. Elea only.
- **The criteria** of a smart album are chosen beside what they match, of which the server tells the count and the
  newest twelve. They need the server and go to it at once. What this version does not know of them stays as it is, and
  criteria in a later form are left alone. When others see the album, the user first accepts that they see whatever the
  new criteria match.
- **Whom an album is shared with** everybody in it sees; the owner shares it, says what each may do, ends it and allows
  downloads. That and leaving an album need the server and are not queued, so nobody believes an album is private while
  that waits. Sharing a smart album asks first, and says why one that leaves people or places out cannot be shared.
- **Links** to an album of the user are listed, made, changed and revoked, not queued either. The address of a new one
  is shown once, never stored, and copied with the hint that keeps it out of the history of a clipboard manager. A
  change sends only what the user changed, so what somebody else changed meanwhile stays. A link may let guests add
  photos where the server does, and the list leads to [what they sent](#from-guests).
- **Once sharing ends,** the entries and all pictures fetched for them are deleted as soon as the app hears of it, also
  while a picture is still on its way, and a viewer that shows one moves on or closes. Pictures of albums are in a
  directory of the cache apart from those of the libraries.

## From guests

What guests sent through links to the user's albums has a page of its own, by who sent it, with those that wait and those
the user declined. It is in the dock while the server lets guests send anything or there is something to decide about;
the notices and the links of an album lead there as well.

- **Tiles and viewer** are those of the library. Files of guests have keys of their own, far above those of the store, so
  they come through the same models and image provider.
- **A stranger's file is never fetched.** Only the pictures the server made of it are, so a video shows a picture until it
  is accepted. A file the server still checks, or cannot read, says so and has none.
- **Nothing is written to this computer:** the list and the thumbnails, 64 MiB of them at most, are in memory and go with
  the decision, with the page and with the account.
- **Decisions** need the server and are not queued. While the list may be out of date nothing can be decided. When a
  decision fails the list is read again, since the server may have made it, in part or as a whole.
- **Accepting** leaves out what is not ready and says so. Declining can be undone while the message shows, and until its
  days are over from the page. Only deleting is for good, and asks first.

## Collections

The albums lead to a page of the [collections](concept.md#collections), with the names, groups and rules of the web. The
app tells them from its own store, so they are there offline, and an edit that still waits counts as one.

- **After an update** the store does not know yet what belongs to them, so the library is fetched once more. Until that
  is done the page says so, or why it cannot be, and never that there are none. The photos, what waits for the server and
  the pictures stay as they are; a fetch that breaks off goes on where it stopped.
- **An older server** answers `GET /api/collections` with 404. The page says so, search and smart albums offer no
  collections, and the app asks again after each sync. Videos and what was added last need no such server and stay beside
  the albums until the collections have them. So they do on Immich, which has no others.
- **In the store** an asset has what it is as bits, null for one of a server that did not tell, and when the user last
  edited it, with the server's time beside it, as for the edit itself. All collections are counted in one pass on a
  reader of its own; the last result shows until the next one is there.
- **What was added or edited last** goes by that time in the months, which say so, the days and the scale at the side.
  Months are those in UTC, as on the server and in the other apps. The viewer still tells when a photo was taken.
- **Search** lists collections by name beside people and places, and one of them is among its filters.
- **A smart album** can take one as a criterion. Its rule then has version 2, and version 1 again without.
- **What photos show** (see [Concept](concept.md#what-photos-show)) is part of the same bits, with those of the server
  beside them and the queued corrections folded over. The update that brought them fetches the library once more from any
  server, since only the server knows what it looked at before. The group and everything else about it is there once a
  server tells it, or with the first photo that shows something.
- **Correcting** is for photos the user may change, waits in the queue and can be undone for as long as the message
  shows. "Not a receipt" stands in the bar for picked photos within such a collection and in the menu of a photo there,
  "Recognised as…" in the menu of one photo and in the info panel. Taking back says the opposite only of what is still
  as it was said, so what somebody else chose since stays.
- **How far recognising is** only the server knows: the page and an open collection ask while they are looked at, again
  every half minute until all is done. Without an answer an empty collection says that nothing was found so far.
- **QR codes** stand out on the photo together with its text, on the same button and W. A click on one shows all it
  says, with the host set off, and "Open page" there hands exactly the address shown to the browser. The key Return does
  not open it before it was moved to that button. An address Qt would write as another one is shown as text.
- **Pinned** things stand above the groups, see [Concept](concept.md#collections). The menu of a card pins it, moves it
  forward or back or takes it away; the pages of what can be pinned have a button, the menus of albums, people and
  trips an item. Each step waits in the queue on its own and is laid over the list the server last told, so a pin made
  elsewhere meanwhile stays. The app tells places apart by their city, the server by a number: a pin goes to the place
  of the latest photo there, and taking it away takes that of every place of the name. The update that brought pins
  fetches the library once more for these numbers. An older server and Immich offer no pinning.
- **Trips** (see [Concept](concept.md#trips)) stand between what is pinned and the groups: the latest six, and all of
  them behind the title, with the hidden ones on request. The server tells only who was on which when; what a trip holds
  the library finds in its own store, so trips open offline and count what the chosen libraries have. Naming and hiding
  are in the menu of a card and of the page and wait in the queue like pins.

## People

The people of an Elea account can be named, merged, hidden and corrected, by anyone who sees their library (see
[Concept](concept.md#libraries)). On Immich that is done in Immich.

- **Names.** A name somebody of the same library has already leads to the question whether it is the same person,
  compared without case and accents. Nobody is merged without that question, not even when picked from the list.
- **A person's photos** can be taken from them or given to somebody else. That goes for the faces of the person in
  every photo of a stack, whichever of them is shown.
- **The info panel** lists the faces of the photo from left to right, those with a name first. It asks about
  a face the server has a suggestion for, which comes with the details of the photo, and shows three unknown faces of
  a crowd until asked for more.
- **On the photo** in the viewer, names are as on the web (see [Concept](concept.md#names-on-a-photo)): pointing at a
  face, or at its row in the info panel, shows its frame and name, `N` shows all of them until the viewer closes, and a
  click on a name opens what can be done. `P` draws a frame around somebody the server did not find. A double click and
  a drag on a face still zoom and move the photo. Nothing of it appears on videos. Without the server looking for
  faces only its suggestions are missing.
- **Suggestions** wait behind a line of text at the top of the page, which is there only while the server has some.
- **Undo** follows every decision but a cover, for as long as the message shows.
- **No faces looked for.** An empty page then says so. Administrators read where the web app turns it on; the app
  does not, since that takes accepting the licence of the models.

## Stars and keywords

As in the [concept](concept.md#stars-and-keywords): one photo gets them in the info panel, where a keyword leads to the
search for it, and several, or one in the timeline, by a dialog in their menu.

- **Offline.** The store knows them of every photo, and changes wait in the queue in parts of 1,000 photos.
- **Several photos** are changed in one step of the store, so nothing that changes on this computer is lost in between.
  What somebody else changed since the last sync is overwritten. Undo compares each photo with what it got, gives back the
  former stars and keywords where that is still the same in the store, and the message says how many were changed since or
  are gone.
- **By key,** as on the web: 1 to 5 give stars to the photo in the viewer or those picked, 0 takes them away. `Z` goes in
  close in the viewer and back, as a double click does.

## Corrections

The capture time and the location of one or many photos of an Elea account can be corrected (see
[Concept](concept.md#assets-and-resources)), as on the web: from the context menu, the menu of the bar for picked photos
and the info panel, with T and L. A tile stands for its whole stack; in the viewer only the photo shown is corrected.

- **They need the server and are not queued.** What a correction comes to is only known there: what the files say when
  one is reset, which place lies at a location, whether every photo has a time to shift and whether the new one is
  taken. A shift is relative as well, so one queued behind the change of another device would end up elsewhere than the
  timeline showed. Offline the dialogs say so and keep what was entered.
- **One way into the store.** A correction is sent at once and shows with the refresh that follows, so the timeline
  never shows a time the server did not take. More than 1,000 photos go in several commands; when a later one fails,
  the message tells how many were corrected and why the rest were not.
- **Before and after.** The dialog asks the server for the earliest and the latest photo and shows what becomes of both
  before anything is saved. Those without a capture time are left out of a shift and of a change of the time zone.
- **Undo** follows every correction, for twelve seconds, and takes back exactly the commands that were sent.
- **The map** of the places also takes the pin, by a click, by dragging it or with the keyboard. Places are searched on
  the server; nothing goes to anybody else.

## Editing

Photos of an Elea account are turned, cropped, straightened and mirrored and get their light and colour as on the web
(see [Concept](concept.md#editing)): `E` opens the editor, `R` and `Shift+R` turn the photo shown or a selection, `O`
shows the original, in the parts for light and colour the photo without those, `C` and `V` copy and paste light and
colour, `H` shows the history, `A` straightens a photo by [the lines in it](concept.md#perspective), and after `W` a
click on something grey sets the [white balance](concept.md#light-and-colour). The file never changes.

- **Offline.** An edit is queued like every other change, and so is its undo. What the user sees follows at once: the
  app draws the picture itself, by the numbers of the server and the examples every client is tested against, and the
  timeline, the viewer, the covers and the faces take it. It stays until the server's own picture is there, so the
  photo never falls back to how it was.
- **What it draws from.** An edit that only turns the server's picture turns that; any other is drawn from the preview
  of the photo without its edit, with light and colour as they are set. Previews of either kind come from the cache,
  else from the server. One loaded before the photo was edited is still found afterwards. Frames around faces can be
  drawn once the server's picture is there.
- **What stands in.** Where the right picture is not in the cache, the best of what is shows until the server gives it:
  the right one from a smaller picture, or else the server's last one, in its old light and colour but turned as the
  photo is by now. An edit whose look has no table here counts as one that cannot be drawn. After a new crop, or without
  the old one, that has another shape: a tile cuts it as it does every photo, the viewer and the slideshow show it
  whole, and nothing stretches it. It stands in for one version of the photo only, so the next edit or an undo ends it,
  and it is replaced as soon as the server is back.
- **Light and colour** are developed as on the server, by the crate they share. The editor draws them on the graphics
  card, from a table of all colours and maps of the light and the detail; without one, or without OpenGL 3, the workers
  draw a smaller picture. The table is coarse while a slider moves and fine a moment after it rests. A map is made when
  a setting first needs it, that of the detail when its part opens, and kept until the photo is closed. A test compares
  the picture of the shader with that of the crate.
- **Colours beyond sRGB.** Such a photo opens with its preview in sRGB and is then developed in Display P3, from the
  server's preview for editors, which comes in while nothing is held. Zoom, masks and spots stay as they are. The cache
  keeps it, so it is there offline too, and the picture of a queued edit is drawn from it. The photo, the tiles of looks
  and of the history and the magnifier are shown in sRGB. With an older server, and offline if it was never loaded, the
  photo stays with sRGB.
- **The light behind a RAW** ([concept](concept.md#light-and-colour)) lies beside the photo in the editor and is changed
  by tables of its own, so the graphics card gets nothing but those anew while the temperature moves. It is asked for
  whenever the editor opens, a server out of reach a few times more, and takes over once nothing is held and no number is
  typed. The cache keeps it, so it is there offline too, and the picture of a queued edit is drawn from it. Without it
  such an edit is drawn as close to it as the picture comes.
- **The vignette** is a layer of its own over the crop, so it follows the frame while that is dragged and is the same
  with and without a graphics card.
- **The perspective** has two sliders behind an icon beside the angle, which act on the photo as it is seen. The graphics
  card puts the photo in place with the matrix of `crates/protocol`, the one it is turned and mirrored with too; a test
  compares that with the picture the crate draws. Zoomed in, the original shows the same spot as large as the edit does
  there.
- **Masks** (see [Concept](concept.md#masks)) are a part of the editor. A gradient or circle is dragged by its lines
  and handles, or with the arrow keys, which go further with Shift. `B` takes the brush, `X` switches between painting
  and erasing, `,` and `.` make it smaller and larger, `Delete` removes the chosen shape, and with the first one the
  mask. The plus adds further shapes, which stand below their mask in the list; those that are not chosen are thin
  lines on the photo. A pipette beside the brightness has the next click on the photo choose the colour it is left in;
  `Esc` ends that. The area shows in red while it changes and on demand, and goes when a slider changes light or
  colour. The tables of the masks lie one after another in the texture of that of the photo, and where they are is in
  the channels of another: of a slider only one table is new. With masks the tables have 17 steps a side while
  something moves and 65 at rest. The test that compares the shader with the crate has eight masks at once as well.
- **Retouching** (see [Concept](concept.md#retouching)) is another part. Tab goes through the spots and chooses them, the
  arrow keys move what the chosen one shows, further with Shift, and `Delete` removes it. `,` and `.` change its size. The
  search runs in a worker of its own, and while a source is dragged only the areas that change are drawn.
- **Sharpness and noise** (see [Concept](concept.md#sharpness-and-noise)) are among the detail, the radius and the
  protection behind an icon. The workers draw them into the picture the editor works on, by the crate the server has,
  and the graphics card lays light and colour over it. That picture is smaller than the photo, so it shows noise well
  and sharpness only weakly: a magnifier as on the web shows both in the pixels of the photo. The arrow keys move it,
  further with Shift, and holding it shows the photo as before. The note below the photo says that, for nothing lies
  over the picture in it. While it is there the photo follows these amounts once they rest, so that the workers have
  time for it. It shows no grain. When the full size cannot be had, it says so. The original shows noise and sharpness
  as in the file.
- **Masks of the subject, the sky and persons** (see [Concept](concept.md#masks)): "Subject" and "Background", "Sky" and
  "Everything but the sky" stand under the same plus where the server said last that it finds them, or where a mask of
  the photo is of it already. Where it does not, only admins see them, with a hint where to turn that on. What a mask or
  the photo has no room for cannot be chosen, and the menu says why. While the server looks, the rest of the editor goes
  on; Escape ends the search, and so do undo, saving, another photo and removing the mask it was for. Taken from a mask
  or as what that is only within, there are only the subject and the sky themselves.
  - **One person of several** is chosen as in the web app, from all the server finds: on the photo, or in the panel from
    small pictures in place of the other controls. Who is under the pointer or has the focus shows on the photo. The arrow
    keys go through them and Enter takes one. Escape and undo give up the choice or the search and do nothing else; the
    history and another part of the editor give it up as well. A further shape of a mask that is of somebody already is
    of the same person without asking.
  - **The maps** are kept with the pictures of the photo and are the ones of them that never make room for others, as an
    edit that is not on the server yet is drawn with them. The SHA-256 is checked whenever one is read. Without all that
    its masks name, the photo shows the last picture of the server, and the editor says what is missing instead of
    opening it.
  - **On the graphics card** the masks lie in their texture twice, with nothing of what they are of and with all of it,
    and a further one tells for each pixel by its colour how far it lies between the two. A photo with two maps has both
    in that one, below each other, and only there the second is worked out. A photo without such a mask is drawn as
    before.
- **An older server** does not draw texture, clarity, dehazing, vignettes, grain, a perspective, masks, their colours
  or further shapes, spots, sharpness or noise reduction and refuses them. The app keeps what the server last said of
  that, so offline too it hides them in the editor. A photo that has them already is drawn with them and keeps them.
- **A refused edit** is told: when the photo was changed elsewhere meanwhile, the app says that the edit was not saved,
  and the message stays until somebody is at the window.
- **Looks and presets** show as pictures of the very photo, and what is laid on keeps its strength between 0 and 100. The
  app fits them itself: by the thumbnail without the edit, which is what the server judges, with the crate they share,
  so both find the same settings, and a test asks both. Without that thumbnail a look is laid on without being fitted,
  and the editor says why; there is no correction then. The presets come with every refresh and are kept in the store.
  The table of an imported look is named by its content, so the cache keeps it as it is; a look without its table cannot
  be chosen. Signing out removes both. A preset with settings only a newer version knows is counted, not offered.
- **Improvements of the sky, persons and the subject** (see [Concept](concept.md#masks)) have their place beside the
  looks, where chips choose between the whole photo and these. What each is, whether it suits the photo, how strong it
  begins and whom it is for comes from `crates/editing`, which reads the photo as it is kept here. A chip is there where
  the server said last that it finds such, or where a mask of the photo tells where that is.
  - **The search begins by itself** once the photo is open, for the sky and then for persons, and ends with that photo.
    A mask somebody asks for meanwhile does not wait behind it. What goes wrong is said only to those who choose the
    part, which tries once more. What it finds serves masks as well, and the other way round.
  - **Small pictures** choose between all persons and one of them, as for masks but without tints on the photo. What one
    has goes over to the next as one step. Without anybody in the photo the chip is called "Subject", and the server
    looks for that only once somebody chooses it.
  - **Offline** an improvement that was saved can be made stronger, replaced or taken away, as the maps of masks are kept
    with the photo.
  - The arrow keys go through the tiles, Enter lays one on, and once more takes it away, which a screen reader says.
- **A look over many photos** is chosen on the first of them, from the menu of the bar for picked photos and the context
  menu, with the controls of the editor. Every photo is fitted on its own by its thumbnail, on up to four processors,
  with a handful of photos in memory at a time. Nothing is saved before all are fitted, so closing the dialog, signing
  out or quitting meanwhile leaves nothing behind; a photo somebody edits meanwhile is fitted once more. Then all of it
  shows at once, goes to the server in commands of 100 photos and has one undo. A photo without a thumbnail here or
  there keeps what it had and is named, to be tried again. Videos and photos a newer version edited are left out. When
  the first photo is out of reach, one whose picture is kept takes its place in the dialog.
- **Light and colour of a photo for others** are copied and pasted in the editor, from the context menu, the menu of the
  bar for picked photos and that of the viewer, by key also with Ctrl, as text is. They replace all light and colour of
  the others, exactly and with the style in them, and never turn or crop. Nothing has to be fitted, so a command holds
  up to 1,000 photos, and all of it has one undo. Photos a newer version edited keep what this one does not know. What
  was copied is in memory alone: it goes when the user signs out or quits. The menu says what keeps either from being
  done.
- **The history** takes the place of the controls: the steps since the photo was opened, every edit that was ever saved
  with the steps that led to it, and the original, each with a picture and in words. The library finds out what changed
  and the app puts it into words. Going back to one is a step of its own, so nothing is lost. What was saved is asked for
  each time, so offline there are only the steps. A state only a newer version knows is listed, but cannot be gone back
  to. A bookmark keeps any other as a version, or no longer.
- **Versions** ([concept](concept.md#versions)) of the photo in the viewer lie in a strip below it, opened from its menu
  or with `Shift+V`. Left and Right go through them, a right click or the menu key names, renames or lets go of one. The
  app draws them itself as the editor does, without the server: small ones for the strip, and the one that is picked in
  full in the place of the photo, of which there is never more than one in memory. "Show this one" shows it everywhere,
  and it stays in the place of the photo until that has its own picture. The menu of the editor saves as a new version.
  Choosing and naming wait for the server as edits do; undoing a save takes its names back here at once. The server's
  code compares states (`crates/protocol`), and one with settings only a newer version knows can be named, but not
  chosen. The store update that added versions syncs once from the start.
- **What it does not know stays.** Turning or cropping keeps light, colour and the style that made them, down to
  settings of a newer version. What a newer version set beyond them can be turned and taken back, but not opened in the
  editor. When the table of a look cannot be loaded, the editor shows everything else and says so.
- **One command.** The editor saves once, with every step since it was opened, and closes. For a photo somebody put in
  the trash meanwhile it says so and stays open with everything in it. Leaving with changes asks first.
- **Undo** follows every edit, for as long as the message shows. What somebody else changed since stays.
- **The original** is the untouched file where the photo arrived with an edit and Qt can decode it, otherwise the
  picture without the edit made here, labelled "Without the edit" when that is not the original. The file itself is
  fetched only when asked for and shown with at most 3,840 pixels on its longer side.

## Notices

On an Elea account the app shows the user's notices (see [Concept](concept.md#libraries)) and what needs their
attention (the alerts in [Implementation](concept.md#implementation)); Immich has neither.

- **In memory, not in the store.** Notices are account data outside the sync, so the library fetches every page of
  `GET /api/me/notices` and the setting with each refresh and keeps them until the next one, sign-out or a change
  of account. An app that starts offline has none until it reaches the server.
- **Fetched before the sync, kept after it.** A notice then never names an asset the store does not show in the
  trash yet. A fetch that began before the user marked a notice seen or changed the setting is dropped, so the
  notice does not come back unseen.
- **Bell.** Elea accounts have it beside the account button; it counts what the user has not seen. Its list begins with
  the alerts: what is wrong, what follows from it and where to look. The app has none of those pages and says where
  they are in the web app instead of linking there. An alert goes by itself once it is solved; a phone that fell silent
  can be said to be no longer used (`PUT /api/devices/{id}/use`).
- **Shared albums** follow: who shared which album and what the user may do in it, with a way to open it.
- **Trash notices** come last: who put how many of the user's assets in the trash, when, how many are still there and
  how many were deleted for good. One restores what is still in the trash or shows it in the trash view.
- **Seen.** All of them are marked with `POST /api/me/notices/seen`. An alert solved in the meantime just goes.
- **Trash view of a notice.** It shows what the notice names that is still in the trash, whatever the library
  filter says, and offers the whole trash.
- **Setting.** The account menu turns trash notices off and on (`PUT /api/me/notice-settings`) for every client of
  the user.

## Hidden photos

On an Elea account the user can hide photos from their own sight (see [Concept](concept.md#hidden-photos)).

- **Hiding** is in the menus of a photo and of what is picked. The question says what the server knows of it: what goes
  along with the stacks, what the others go on seeing in the shared library and what disappears for others from albums
  and links. Without the server it says that this is not known. The change waits in the queue like others, and the
  message takes it back.
- **Off this computer.** The pictures of a hidden photo leave the disk cache at once, offline too, and when the sync
  names one hidden or deleted elsewhere. One still on its way is shown but not kept. What an app that ended too early or
  an earlier version left goes with the next start, in the background.
- **The area** stands among the albums, for everybody and without a number. It opens with the password of the account;
  who has none is led to the web app.
- **In memory alone.** The library asks the server for what is in the area once it is open and gives it keys of its own,
  from 3 · 2^51 on and none of them twice, so no picture is taken for that of another photo. Neither the list nor a
  picture is written to the disk. What is saved from there is a file the user asked for.
- **It closes** when the user locks it, leaves the page, signs out or does nothing for five minutes; a video that plays
  keeps it open. The time of day counts, so it is closed after the computer has slept.

## Design

Direction "Canvas", structured the way Apple Photos structures a library, without copying its look.

- Photos sit on a dark ground that takes on the colours of what is in view. Generous page margins and space
  between months; the photos themselves sit close together.
- The header names the page and the time span in view. Month headings are large, with place and count below,
  and stay pinned under the header while their month scrolls by.
- Zoom levels: **Years** and **Months** show cards with a key photo, **All Photos** shows every asset in a grid
  that zooms from a mosaic (some photos span two cells) to a dense overview.
- The viewer shows a photo as large as the window allows over a blurred, colour-matched ground, with an info
  panel for date, place, camera and people. Below a photo of a stack lies a strip with all of them: Up and Down go
  through it, `Shift+K` makes the photo shown the key photo.
- Enlarged beyond the picture it is shown by, a photo on an Elea server gets all its pixels: from its file, or from what
  the server makes of a RAW and of all that this computer cannot read, a HEIC without its decoder among them. An edited
  one gets the drawn edit, and never the photo without it. It is read and decoded beside the interface, in smaller sizes
  as well. The graphics card gets it in tiles of 512 pixels, no larger than the screen can show them and only what is in
  view and just beside it: at most 8 with each frame, all pictures of a window together, and at most 256 MB. Above
  50 megapixels it is made smaller. What was fetched stays in the cache, and the pixels leave the memory when the photo
  fits the window again. While they come and when they cannot be had, a note says so.
- A frosted dock at the bottom holds the destinations (Photos, Albums, People, Places, Memories, Search and, where
  there is something of them, From guests) and the zoom; the header holds what is done with all of the page, such as the
  selection, as icons.
- Its own icon set; the typeface is Fira Sans, bundled.

## Timeline

- One continuous, virtualised scene-graph item over the whole library. The layout per zoom level is computed
  from aspect ratios alone, so the scroll position is exact and jumping to a date is instant.
- Zoom levels morph into each other; the photo under the pointer stays in place.
- Thumbnail sizes follow the tile size on screen; textures are created within a per-frame budget.
- Tiles from 56 px on carry small marks: the number of photos in a stack and, unless only the shared library is
  shown, the people icon on photos of it at the top right, the Live Photo icon at the bottom right. One texture
  holds all marks, so they cost one draw call.
- To a screen reader the timeline is a list, called after the tile the arrow keys are on: what it is, when and where it
  was taken or which guest sent it, whether it is a favourite or selected, and how far along it is. Each step of the
  keys says so, scrolling does not, and nothing of it is worked out unless a reader runs.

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
including zoom morphs. `elea --bench` measures the timeline of the signed-in library and fails when nobody is signed in.

## Risks

- Immich API changes between major versions. The client checks `/server/version` and refuses unsupported
  versions with a clear message.
