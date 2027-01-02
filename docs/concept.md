# Concept

Elea grew out of a native desktop client for Immich. Its Rust core and Qt app move into this
repository and become clients of Elea's own server, next to a web app and mobile apps.

## Goal

A photo server for one household: a few people, their phones and decades of photos, with a shared
library that works the way iCloud Shared Photo Library does. It replaces Immich once it has proven
itself; until then Immich keeps running and stays the safety net.

The server is open source under AGPL-3.0. Anyone can run it, so it ships as a Docker image for amd64
and arm64 and runs well on a Raspberry Pi 5 or a NAS with 4 GB of memory.

Within scope: up to 10 users per server, 500,000 assets and a few terabytes, one machine.
Not a goal: hosting for many households, federation, a plugin system.

## Libraries

The data model starts from ownership, because everything else (sharing, sync, deletion) follows
from it.

- Every user has a **personal library**. A server has at most one **shared library**; its members
  are some or all of the users. Any user creates it while there is none and is its first member;
  members invite other users, who join only by accepting; any member renames it.
- An asset is in exactly one library at a time. Moving it changes that library, never copies it.
  The asset remembers its **contributor**, the user who brought it in.
- In the shared library every member may edit, favourite, caption, add to albums and delete.
  Favourites and captions of a shared asset are the same for every member.
- **Contributing:** per user a set of rules applied as assets arrive: everything, or everything
  taken from a start date, each optionally limited to camera photos. Without a rule nothing is
  shared automatically; manual moves work in both directions at any time. Rules by person in the
  photo may follow. Only members set rules, and a rule is checked once, when an asset
  arrives: it matches when it has no start date or the asset's local capture date is on or after
  it, and, if camera-only, the asset is a camera photo.
- **Camera photos** are those the device reports as taken with its camera (not a screenshot, saved
  image or download). Without a report from the device, an asset counts as a camera photo when its
  metadata names a camera.
- **Moving back:** only the contributor can move an asset from the shared library to their
  personal library. Deleting removes it for everyone; the contributor is told and is the only one
  who can delete it from the trash for good.
- **Notices** tell a contributor, while still a member, that others put their assets in the
  trash; their own deletions tell them nothing. What arrives while they have a notice not yet seen
  joins it, from any member at any time, so it reads "Ben and Cleo put 14 of your photos in the
  trash" and the badge counts notices, not photos. Once seen, the next deletion starts a new notice.
  Restoring takes an asset out of its notice and an empty notice goes; deleting for good keeps
  telling of it. Each user turns each kind of notice off or on, for every client; off marks the open
  ones seen and records nothing, and on does not catch up. Leaving drops the leaver's notices of the
  library and dissolving all of them. The bell also shows what needs attention, such as a full disk or a phone that
  stopped backing up (see **Alerts** below). Notices are account data (`/api/me/notices`), not synced;
  seen ones are forgotten after the trash period.
- A move of several assets happens for all of them or none; assets in the trash are not moved. An
  asset whose file the target library already holds is moved anyway and left to the duplicates
  review.
- **Leaving:** a member who leaves chooses to keep a copy of everything or only of what they
  contributed. Copies share the stored original; only the metadata is duplicated. The copies are
  the leaver's contributions, leave out what is in the trash and take over the leaver's own keys.
  The leaver's contribution rules end. When the last member leaves, every asset of the shared
  library moves into their personal library, and the library, its invitations and all rules go.
- **People** belong to a library. Those of the shared library are the same for every member, and each of them may
  name, merge and correct them, mark somebody in a photo whom the server did not find, and say that a find is no
  face; those of a personal library are its owner's alone. The server groups faces and may ask
  whether two are the same, but it never merges people and never changes what a user said. A photo that moves to the
  other library takes its faces along but not who they are: a name is written for the members of its library, and
  moving a photo is not agreeing to show them the owner's names. The server remembers it, unseen, for when the photo
  comes back. Dissolving the shared library moves its people with it, and a member who leaves with copies gets a copy
  of the people they show.
- Clients show both libraries together, as Apple Photos does. One of them alone is a filter behind an icon in the head
  of the photos, for the whole client and until it starts again. Other pages follow it and show the coloured icon only
  while it leaves something out. The search has filters of its own.
- **Trash:** deleted assets stay in their library's trash for 30 days, configurable per server.
  Any member puts an asset of the shared library in the trash or restores it; deleting it for good
  before its time is up is the contributor's, in a personal library the owner's. Clients show who
  trashed an asset and the days left.
- Albums belong to a user and can hold any asset the user can see. They show only what the user
  still sees and what is not in the trash; a leaver's albums follow the assets to the kept copies.
- **Shared albums:** the owner shares an album with single users of the server, each to look at it or to add to it as
  well, changes that and ends it; a member leaves whenever they like. A notice tells them of it. See
  [Shared albums](#shared-albums).
- **Hidden photos** are out of a user's own sight, everywhere but in an area that asks who they are. See
  [Hidden photos](#hidden-photos).
- **Smart albums** fill themselves by criteria, for example a person and a year. See [Smart albums](#smart-albums).
- **Album links** show an album to people without an account. Only the album's owner makes them,
  as many as they like, each with a label only the owner sees, an expiry unless turned off (30 days are
  suggested), an optional password, and downloads off unless allowed. The list marks links that expire
  within a week. A link shows the album's title and what the owner sees in it now,
  outside the trash and in its order: photos and videos with their capture time, nothing of place,
  camera, captions, people or file names. The file of a video that plays tells nothing beside the picture and the sound.
  Downloads tell nothing of place and camera either, unless the owner chooses the originals for a link: a photo comes in
  full size as a JPEG with its capture time without the offset from UTC, artist and copyright, a video as it plays. The
  list marks links that give originals. Links from before the choice go on giving them. Of a photo edited in
  Elea a link gives only the edited picture, as what a crop took away may have been taken away on purpose; the link
  dialog says so. A link stops working when it expires, is revoked, its album is deleted or its owner disabled, and
  its visitors cannot tell these apart.
- **Guests add photos** through an album link whose owner allows it, once an admin has allowed it for the server. The
  owner looks at them first. See [Photos of guests](#photos-of-guests).

These rules follow Apple's Shared Library where its behaviour is documented. Where it is not, the
choice above is ours.

### Hidden photos

A user hides photos and videos from themselves, so that somebody who holds their open phone or sits at their open
browser does not come across them. It protects against that and nothing else: the files are not encrypted, and whoever
runs the server can read them, which the app says.

- **Everybody hides for themselves.** Photos of the shared library can be hidden too. The other members go on seeing
  them and are not told, and the dialog says so. Whoever brought such a photo in can move it to their personal library
  and hide it there instead, where the others lose it as with any move.
- **Hidden is gone:** from the timeline, search, places, people, memories, trips, collections, duplicates, notices,
  albums, pins and every count, and from the user's other devices. Outside the area a hidden photo answers like one that
  does not exist, so nobody can ask whether there is one. The archive, in contrast, only tidies the timeline.
- **What shows the same goes along:** all of a stack, the RAW and the video of a photo, and every copy of its file in the
  user's libraries. So does what joins them later: another shot of the burst, or the same file from somebody else.
- **Albums** keep the entry, and it shows again when the photo does. From the user's shared albums and links it
  disappears for the others too, and so does what the user added to the albums of others. The dialog says how many
  photos that is. Somebody who has the photo in a library of their own sees it in the album still.
- **People** stay as they are and keep what they are called; a hidden photo neither counts for them nor is their cover.
- **The area** is in the library and always there, without a number and also when it is empty, so it gives nothing away.
  It opens with the password, a passkey or a linked provider, on Android with the fingerprint too, never with the PIN
  of the phone, which those who may borrow it often know. It closes five minutes after its last use, when the user locks
  it or leaves its page, and when the server restarts. The web app closes it in every tab of the browser at once.
  Hiding a photo needs no confirmation, and it can be undone for five minutes; after that only the area shows it again.
- **It needs the server.** Pictures of hidden photos are not kept on a device. Hiding works offline and is made up for.
- **The trash:** what is put there from the area stays in the area and is marked, and its days run as ever. In the
  shared library it is in the trash for everybody, and its contributor is told as of any other.
- **Moving and leaving:** the mark stays when a photo changes libraries, and on the copy a leaver keeps.
- **Uploads and imports** take a hidden file for one that is there. It is not stored again and stays hidden. A photo in
  the locked folder of another service stays out of an import, as before.
- **Exports** go without hidden photos and say so, unless the user asks for them, which needs the area open. The export
  on the command line and the backups hold everything. Going back to a snapshot keeps hidden what was hidden then or is
  now.

### Shared albums

A shared album is a second way to a photo, beside the library it is in. It leads to what is in the album, for as long
as it is in it and the user belongs to it, and to nothing else: search, timeline, places, people, memories, duplicates,
exports and sync know the libraries alone.

- **Whose photos:** whoever may add to an album adds what they see in their own libraries, so also what others brought
  into the shared one, as every member of that may use it. What somebody sees through an album alone they cannot add
  elsewhere: only who has a photo passes it on.
- **An entry stands on whoever added it.** It shows the others the photo while that user belongs to the album, their
  account is enabled and the photo is in a library of theirs. When it moves out of their sight, goes to the trash or
  their account is disabled, the album hides it, and shows it again when that is over. Nobody has to think of the
  albums a photo is in before moving it. Whoever has the photo in a library of their own sees it in the album in any
  case.
- **What a member sees** of a photo they do not have is what a link shows: the picture, the capture time and who added
  it. Not the place, as it often is somebody's home; not camera, caption, file name, favourite, stars or keywords; and
  no people, whose names are written for the members of a library. Of an edited photo they get the edited picture alone,
  neither the history with who edited it, its [versions](#versions) nor the tables of its looks: what somebody tried and
  took back is theirs.
- **Downloads** of originals are off until the owner allows them, since an original carries its place. While they are
  off, a video plays as it does by a link, from a file without its place. Switched on, it covers what the owner added
  and what others add from then on: somebody who added a photo while nobody could download it did not agree to more.
- **Changing:** a member changes nothing about photos that are not in their libraries: no caption, favourite, archive or
  trash, no turning, cropping, light or colour. They take out what they added, the owner takes out anything. Only the
  owner renames and deletes the album and makes links.
- **Leaving:** what a member added leaves the album with them, whether they go or are taken out, and the photos stay in
  their library. The owner's dialog says how many before it asks. Somebody who leaves the shared library keeps what they
  added from it as far as they keep copies.
- **A disabled owner** shares nothing: the album is out of the members' reach until the account is enabled.
- **The cover** is what the owner chose, or else the photo added last, of a smart album the one taken last. Each user sees
  the choice only while the album shows them that photo, and the server's own otherwise. It comes back with the photo,
  and a duplicate or a copy that takes its place takes over.
- **Links** to a shared album show only what the owner sees in their own libraries. A member agreed to the people in
  the album, not to everybody with a link; the link dialog says so.
- **Undo:** adding to an album and taking out of it can be undone for 30 days, once, by whoever did it. What others
  changed since stays.

### Smart albums

A smart album holds criteria instead of photos and shows what matches all of them now: library, people (all or at least
one of them), time (a year, dates, the last days or months), places, photos or videos, favourites, a collection, at
least so many stars or none, keywords (any of them or all), cameras, who added it, other albums, and people and places
to leave out. Smart search is no criterion, as it ranks and does not decide. An album is smart from the start or never.

- **What it shows** is what its owner sees in the timeline: nothing from the trash or the archive, a stack once, a photo
  in both libraries once. New photos, corrected times and places and recognised people count at once. The last days
  and years go by the capture time as the camera showed it, today by the time zone of the server.
- **Adding and taking out by hand** is not possible; whoever wants that makes a normal album.
- **People** stay the same when they are renamed, hidden or merged, and count in the personal and the shared library
  when they have the same name in both.
- **What is gone** never makes an album show more. Where any of several people, places or albums is enough, the others
  still count; where all people are wanted or something is to be left out, the album is empty. The owner sees that a
  criterion no longer holds and can change it.
- **Sharing** hands out photos that nobody has looked at before, also those others add to the shared library. So the
  owner has to agree to that for each new member, each new link and each change of the criteria while others see the
  album. Members only look. They are not told the criteria, which name people and places.
- **An album that leaves something out is not shared.** A face nobody recognised or a photo without a place would show
  the others what was to stay back.

### Collections

Collections need no criteria from anybody: photos and videos that belong together by what is known about them. They have
a page of their own beside the albums, in three groups.

- **For you:** recently added, recently edited and taken by me. "Recently" is the last 30 days, and the photos go by
  when they arrived or were edited. Recently edited are the photos with an edit the user made themselves; going back
  to the original is none. Taken by me is what the user contributed and a camera took, neither from a guest nor taken
  over when leaving the shared library.
- **Media types:** videos, Live Photos, selfies, panoramas, bursts, screenshots and RAW. They go by what the files say.
  A photo sphere is a panorama, a stitched picture that says nothing of it is not.
- **Content:** documents, receipts, handwriting, illustrations and QR codes. They go by what a photo shows, which the
  server recognises by itself. See [What photos show](#what-photos-show).
- **What they hold** is what the timeline of the chosen library shows: nothing from the trash or the archive, a stack
  once, a photo in both libraries once. A collection without anything is not listed, nor is a group without any.
- **Pinned** stands at the top of the page: what somebody put there themselves, in their order. Favourites, the places,
  a collection, a trip, an album, a person and a place can be pinned, from their menu or page. Whoever pins nothing
  sees no difference, and what is pinned stays where it was as well. Pins are each user's own.
- **A pin says only what it is of.** Name and picture come from where the user sees that anyway. What they no longer see
  is not among the pins and is there again once they see it. An album that is deleted takes its pins with it, and a pin
  goes on with who takes over from a person: after a merge, or as their copy after leaving the shared library.
- **Search and smart albums** take a collection as a criterion. Taken by me and recently edited are then the owner's,
  also for those an album is shared with.

### Trips

A trip is an unbroken run of photos and videos taken away from home. The server finds them by itself, from places and
times alone; nobody has to begin or end one.

- **Home** is around where somebody takes photos in the most weeks of the year about a quarter. It moves along when they
  do, and a long journey with photos every day does not become it. Other places with photos in at least 6 months of
  that year are usual ones, such as grandparents or a second home, and count as home. With photos on fewer than 20
  days of the year, home is not known and nothing is a trip: rather none than a wrong one.
- **Away** is more than 50 km from all of these. A photo from home ends the trip, and so do more than 4 days without one
  that has a place. It has at least one night and 10 photos or videos. A day ends at five in the morning, so a late way
  home is no night away. Photos without a place belong to it when they were taken between its first and its last.
- **Together:** each person is looked at on their own. Trips at the same time and within 50 km of each other are one, so
  the photos of those who stayed at home are not among them. Of the others a user sees only what is in the shared
  library, and only that tells them where the others live. So everybody has trips of their own.
- **What it holds** is what each of them took with a camera in that time: nothing from the trash or the archive, no
  screenshots, nothing from guests or taken over when leaving the shared library.
- **Its name** is where at least half of it was, a city or else a region, or else its countries. The user can name it,
  for themselves alone, and hide it. When photos are added it stays the same trip. One with a name stays even when the
  rule finds none there any more, and one that was hidden stays hidden.
- **Where:** the latest stand among the collections, which lead to a page of all. A trip can be pinned.

### What photos show

The server tells documents, receipts, handwriting and illustrations by how a photo looks and reads QR codes, so all of a
kind are in one place. It would rather miss a photo than put one where it does not belong.

- **Documents** are written pages and forms: letters, invoices, contracts, certificates. A receipt is found among the
  receipts and a screenshot among the screenshots, not here as well. **Handwriting** is a page or a board somebody wrote
  on, not a form with a few words filled in. **Illustrations** are drawn, painted or made on a computer. Identity cards
  are no kind of their own.
- **Correcting:** "Not a receipt" takes photos out of the collection they show in, and "Recognised as…" says for one
  photo what it is. Whoever may change the photo can do both, for everyone who sees its library. What somebody chose
  stands above what the server finds, today and with any later rule. QR codes are read, not judged, so there is nothing
  to correct.
- **How far it is:** a collection says while photos are still to be looked at, and never that it is empty before that.
  When smart search is off or its model missing, or `elea-ml` cannot run, the page says so. What was found stays.
- **A QR code** is marked on the photo when asked for, with the text in it. A click shows what the code says. An address
  of a page is shown with its host set off, and only a second click opens it. Letters of other alphabets in the host are
  pointed out, and characters that hide or turn others are spelled out. Anything else can only be copied. The server
  never follows a code.
- **Who sees it:** members of the library. Links, shared albums and guests are told neither what a photo was recognised
  as nor what its codes say, but as pixels they are in the photo.
- **The apps** have all of it, see [Collections on Android](#collections-on-android) and [on the
  desktop](desktop.md#collections).

### Photos of guests

At a wedding or on a school trip somebody without an account opens a link, says their name and sends photos and videos.

- **One right per link:** look at the album, look and add, or only add. A link that only adds is a letterbox: it names
  the album and shows nothing of it. Only links to albums filled by hand can take photos, and a new link only shows.
- **An admin turns it on** for the whole server, as the server then opens files of strangers. While it is off, links
  keep their right and only show.
- **Nobody but the owner sees what was sent** until the owner takes it in: it is no asset yet, so the album, the
  timeline, members, links, search, people, memories, sync and export do not know it.
- **Taking in** makes it a photo of the owner in their personal library and an entry of the album. The name the guest
  gave stays with it as information. It is always shown as that of a guest, since anybody can give any name. If the
  album is gone, the photo goes to the library alone. What the owner has already is marked, and taking it in again adds
  no second one.
- **Refusing** can be undone for 7 days, then the file is deleted. It can be deleted for good at once, after a question.
- **Undecided files are deleted 60 days** after the last one of their batch arrived. The owner is told 7 days before,
  and nothing is deleted sooner than 7 days after that. The guest reads that the photos wait for the owner.
- **When the link ends**, by its date, by being revoked or with its album, an upload under way stops. What arrived whole
  still waits for the owner. Nothing arrives while the owner is disabled.
- **Guests are told nothing** about the library: a photo the owner has is answered like any other, and nobody learns
  what became of theirs. They cannot take back what arrived.
- **Place and time** stay in the files, which the page says before anything is sent. Leaving out the place would mean
  to change the file, and to do so reliably for every format, in maker notes and in videos, is more than can be
  promised.
- **A notice** tells the owner once per link and burst of files, not once per photo.

## Assets and resources

- An **asset** is what the user sees as one item. Its **resources** are the files behind it: the
  original photo or video, the paired video of a Live Photo, an edited rendition, the RAW of a
  RAW+JPEG pair. This matches `PHAssetResource` on iOS and the probe's `asset#resource` keys.
- Originals are never modified. Edits made on a device arrive as an additional resource; those made in
  Elea are settings kept with the asset (see [Editing](#editing)).
- Every resource is identified by its SHA-256, computed while it streams in. The same bytes are
  stored once, however many assets or libraries refer to them.
- **Capture time** is stored as local wall-clock time plus the UTC offset when the file has one.
  Without an offset, the time zone is looked up from the GPS position; without a position the
  time stays local and is marked as such. Without any time in the file, the device's creation time
  of the file stands in, in UTC, marked as coming from the client. The desktop store already sorts
  by local time.
- **Corrections:** the capture time and the location of one or many assets can be corrected: one time for all, a
  shift that keeps the distances, another UTC offset with the same wall clock, another position or none. The value is
  kept with the asset, wins over the files, stays when they are read again and is never written to them; what the files
  say is shown beside it and comes back with a reset. A shift keeps each offset, and correcting the location moves
  neither the clock nor the offset. A correction belongs to the asset, so a Live Photo or a RAW pair moves as one and a
  burst stays stacked; a copy in another library keeps its own. It moves nothing between libraries: contribution rules
  decide only when an asset arrives. In the shared library any member corrects, for all.
- **Roles** of resources follow `PHAssetResourceType`: `photo`, `video`, `audio`,
  `alternatePhoto` (the RAW of a pair), `fullSizePhoto` and `fullSizeVideo` (edits),
  `pairedVideo` and `fullSizePairedVideo` (Live Photo), `adjustmentData`, the three
  `adjustmentBase…` roles and `photoProxy`, plus `sidecar` for metadata files. Cameras, the desktop
  and Immich send `photo` or `video`; a file in any other role needs a key to find its asset.
- The **primary resource** is the asset's photo, else its video; a processed photo comes before a
  RAW, else the earliest. An asset is visible once its primary resource is there.
- An asset **shows** its RAW when the user chose so, else its newest edit, else its newest
  processed original, else its primary resource. Thumbnails and previews are made from that file, and an
  edit made in Elea applies to it.
- Metadata read from the files (EXIF, QuickTime, XMP) is kept raw next to the parsed fields, so a
  better parser later can rerun without the originals leaving the disk.
- A photo **with motion** is one with a paired video, or one whose shown file holds a video itself. Android
  cameras write such motion photos: an MP4 behind the JPEG or in a box of the HEIC, found through the XMP
  (Motion Photo, the older MicroVideo) or Samsung's trailer. The API calls both a Live Photo. An edit that lost
  the video has no motion, nor has the RAW of a pair.

### Pairs and stacks

One exposure is shown once, however many files it came as. This is matched on the server, so it
holds for every way in: phone, upload in the browser, the imports from Immich, a Takeout or a folder.

- **Pairs** are files of the same exposure: RAW and JPEG or HEIC from a camera, a photo and its
  Live Photo video, an original and its edited rendition. They become one asset with several
  resources. iOS already delivers them grouped; everything else is matched on arrival.
- Camera files are paired by camera body (serial number or model), capture time including
  subseconds and, where present, image number or unique id, never by filename alone: the JPEG may
  arrive from the phone over the camera's Wi-Fi and the RAW days later from the desktop. A RAW
  pairs with a processed file of the same make and model taken at the same second and subsecond,
  among the uploader's own assets they still see, when the subseconds are not zero or image
  number or unique id agree, and no serial, image number or unique id differs. It takes exactly
  one such asset still missing that half; otherwise the file becomes an asset of its own. A Live
  Photo's photo and video pair by their content identifier the same way.
- A pair shows the processed image (JPEG or HEIC) by default, with a RAW badge. The user can switch
  the asset to show the RAW and export either file.
- The size and duration of an asset are those of the file it shows: of what a phone or another
  program made of the original, once that is there, and of the RAW while that is chosen.
- **Stacks** are separate exposures that belong together: bursts and exposure brackets. Each stays
  its own asset; the stack is shown as one with its key photo and opens to the rest. Bursts are
  stacked automatically from the burst id the camera writes, per library. The key photo is the
  earliest, since the metadata read does not tell which one the camera picked, until someone who
  sees the library picks another; it stays the key while it is in the stack. A stack is not taken
  apart by hand: it follows the burst id, so the next file of the burst would stack it again.
- A RAW and a JPEG that are two assets in Immich become one asset on import, by the same matching.

### Duplicates

Duplicates are handled in three levels, each with its own certainty. Nothing is merged or deleted
without the user unless no information can be lost.

1. **Identical files** (same SHA-256 and size) are certain. The bytes are stored once. The same user
   uploading them again gets the existing asset back instead of a new one. When two members
   contribute the same file, the shared library keeps one asset with the first contributor.
2. **The same asset seen again:** an asset is also known by its keys: `(device, local id)`, the
   iCloud identifier that stays the same across a person's Apple devices, and the Immich id. A known
   key with new bytes (an edit, a newer rendition) adds a resource to the existing asset. A phone
   skips an upload only on proof, a known key or a known hash, never because something looks
   similar. A key of an asset the uploader cannot see is ignored, so it never reveals another
   user's asset, and a client is shown only its user's own keys.
3. **The same photo in a different file** (recompressed by a messenger, exported with changed
   metadata, HEIC and its compatible JPEG, a Google Takeout copy) is found by a perceptual hash of
   the pixels together with capture time, aspect ratio and colour; videos by duration and the hash
   of their poster frame. Such matches are only suggested, in a review list.
   - Pairs, members of one stack or burst, shots the camera numbered apart, edits of one asset and
     assets a user already merged or dismissed together are never suggested.
   - Merging keeps the best original, whatever was cut from it since: the shared library's over a
     personal copy, then most pixels, then the original format (RAW, HEIC, AVIF, PNG, TIFF, MOV)
     over JPEG or MP4 over the rest, then more metadata, the larger file, the earlier arrival. The
     user may pick another. The kept asset takes over what the others add: favourite if any was,
     every album entry whose owner sees it, a location and a caption or capture time it lacks, and a
     corrected location where its own is only the file's. Differing captions or capture times must
     be picked in the review; the server refuses the merge otherwise.
   - The other assets go to the trash. Restoring them undoes the trashing, not the takeover: the
     kept asset keeps the caption, time, location and album entries it took over.
   - A merge names the assets the user reviewed and is refused when the group shows others by then.
   - The review compares two assets of a group on the whole screen, side by side or in one place to
     flip between, zoomed and panned together at the same spot. It loads the original once the
     screen shows more pixels than the preview and the browser decodes the format. Their fields line
     up below, the place by name with its coordinates: those that differ stand out, the one the keep
     rule decided by marks the value it prefers. The fields share the height with the photos through
     a splitter and can be hidden; the split is kept. All of it comes from what the server already
     stored (metadata, stars, keywords, resources, albums the viewer sees); nothing is read from the
     files for it.
     Keys choose, merge, dismiss and step to the next group, past the loaded page into the next. The
     list and the review share what was chosen for a group.
   - Suggestions compare assets within one library only, so one user's personal library is never
     compared with another's, and within the shared library every member sees them and may merge or
     dismiss them.
   - Search embeddings (stage 4) add candidates such as crops; they go through the same review.

In the combined view, a personal asset whose file is also in the shared library is shown once, and
the user is offered to remove the personal copy: a suggestion of its own, which only the owner sees
and which always keeps the shared asset. The matching is tested against a generated corpus, false
positives first: bursts, brackets, near-identical shots and edits must never be suggested.

### Stars and keywords

For who has sorted photos with another program, or likes to. Nobody has to: a photo without either has at most an
empty entry for them in its details.

- **One to five stars** beside the favourite, which stays what it is. A photo another program marked as sorted out
  (`-1`) has none.
- **Keywords** are plain words without levels. Two are the same whatever their case and however Unicode composes their
  letters. A photo keeps the spelling it got first; a list of them shows that of the oldest photo.
- **From the files:** stars from `xmp:Rating`, keywords from `dc:subject`, else the IPTC keywords. Programs with a
  hierarchy usually write its levels there as well; only a file with nothing but `lr:hierarchicalSubject` or
  `digiKam:TagsList` gives the last level of each. Names the same file gives as those of people in the picture are left
  out. A file takes at most 100.
- **`.xmp` files** beside the photos, as Lightroom, darktable or digiKam write them, come in with an
  [import](#import-from-google-photos-and-folders). The newest of a photo counts, by the `xmp:MetadataDate` in it, else
  the time of the file: its stars instead of those in the photo, its keywords besides them, and its `dc:description`,
  else its `dc:title`, as the caption. What cameras write into every photo by themselves, such as "OLYMPUS DIGITAL
  CAMERA", is no caption, nor is it from Google or Immich. A keyword or caption that only came from an older one goes
  when the newest does not have it. Each stays with the photo as a file of it, unchanged. Times, places and the
  settings of a RAW developer in them are not used.
- **What somebody chose stands above the files.** A keyword taken away does not come back with the RAW of the pair or an
  `.xmp` file, and neither do stars or a caption. The files themselves stay as they are.
- **Like captions**, they are the same for every member of the shared library, any of whom may change them, and go with
  the photo, its copies and its export. Links and people an album is shared with are not told of them.
- **In a search** they are filters: at least so many stars or none, and keywords, of which a photo has all unless any is
  chosen. A smart album starts with any, as it gathers where a search narrows.
- **For a selection** a dialog says what all have and in words what only some do ("on 12 of 40"), and changes nothing
  that is not touched. Of a stack it takes the photo shown. Undoing gives each photo back what it had, except those
  changed since, and says how many these are. The list of a timeline has neither stars nor keywords, so
  `POST /api/assets/labels` tells the web app those of up to 1,000 photos; it compares and then changes, so what somebody
  changes within the same moment is lost. The apps for Android and the desktop compare with their store and do without
  the server, so they overwrite whatever somebody else changed since they last heard from it.
- **Merging duplicates:** the kept photo takes over the keywords of the others and the most stars where it has none,
  except what somebody took away from it.

## Storage

- **Originals** are content-addressed: `originals/<2 hex>/<2 hex>/<sha256>`. A file is written to a
  temporary name, hashed, `fsync`ed and renamed into place; nothing ever overwrites one. No path is
  derived from client input, so filenames are metadata only.
- **On a NAS:** `ELEA_ORIGINALS_DIR` puts the originals, and everything that is renamed into them, on a network share,
  while the database stays on a local disk. The share can be away or be the wrong one: that never makes a photo count as
  lost and never deletes or writes anything.
- **Derived files** (thumbnails, previews, transcoded video) live in a separate directory that can
  be deleted and rebuilt at any time and is left out of backups.
- **Database:** SQLite in WAL mode. One process, one household and a single writer make a database
  server unnecessary, a backup is one consistent file, and the desktop store already uses it.
  Vector search for faces and smart search fits as well: a brute-force scan of 500,000 embeddings takes well
  under a second.
- **Integrity:** a scrub job rehashes originals in the background and reports any mismatch or
  missing file. The Integrity page of administration lists what it found, with each checksum, or says that all
  is well.
- **Export:** a readable copy of a library in folders by year and month, with original filenames,
  edited photos also as they are shown, and a metadata sidecar per asset, so the photos stay
  reachable without the server. The command line writes it to a directory; every user downloads it
  in parts of a chosen size on the account page, for the personal library and as a member for the
  shared one.
- **Download:** a selection of up to 1,000 assets and 32 GiB as one ZIP archive of the originals
  they show, streamed while it is written.

## Backups

- Every day the server writes a snapshot of the database with SQLite's online backup into the
  originals volume and keeps the last 14. Snapshots are on by default; the admin turns them off and
  on in the settings, which also list the snapshots and make one on request. A file backup of that
  one volume therefore holds originals and a matching database. When the originals have a directory of their own, a
  verified copy of each snapshot goes there, so that directory alone is enough to restore from.
- Originals are never changed or renamed, so restic, Borg or rsync only ever transfer new files. The
  documentation ships a tested procedure for them; the server does not copy files elsewhere itself.
- An admin goes back to a snapshot on the Backups page while the server runs, after seeing what would change. A
  snapshot of the present comes first, photos that arrived since stay, and no original is deleted.
- A fresh server offers whoever holds the first admin's invitation to restore from a snapshot in its data directory.
  Before it changes anything, it checks that every resource the snapshot knows exists with the right hash and says how
  many are missing.
- The Backups page says when the last snapshot was, whether the originals were read and intact, and that copies on the
  same disk are no backup.
- Restoring a backup into an empty server is part of the test suite.

## Uploads

- **Protocol:** IETF Resumable Uploads for HTTP. `URLSession` speaks it natively, which the PhotoKit
  extension uses, so a 1 GB video resumes instead of starting over. Clients without it send a plain
  request; both paths end in the same import. [Uploads](uploads.md) describes the protocol for
  client authors.
- A resource is uploaded with its device, its local asset id and its resource type. Resources of
  one asset arrive independently and are grouped by `(device, local id)`; the asset appears once
  its primary resource has arrived.
- A client asks which of its `(local id, resource)` keys the server already has before it uploads.
  A file whose hash the server already stores is linked instead of kept twice.
- On import the server applies the uploader's contribution rules, extracts metadata and queues
  thumbnails. The asset is visible to the uploader as soon as it is stored, with a placeholder
  until its thumbnail exists.
- Every way in ends in the same import, which finds a file's asset in this order: by key, by
  identical bytes in an asset the uploader sees, by pairing, else it makes a new asset in the
  library the uploader's rules choose.

## Sync

Clients keep a full local store and read only from it; the server is the source of truth.

- Every row that a client mirrors carries the sequence number of its last change, from one counter
  for the whole server. For a user, a row counts as changed at that number, or at the user's
  joining of its library when that came later, so joining sends what the library held.
- `GET /api/sync?after=<cursor>` returns, in pages, the users by name, the user's libraries with
  their members, stacks, assets with their resources, the user's albums and album entries, and
  tombstones, with a new cursor and whether more follow. A first sync is the same request without a
  cursor. Rows are ordered by sequence number, then kind (tombstones first), then id, and the
  cursor names the last row sent, so the rows of one change split cleanly across pages and writes
  between pages arrive later.
- Anything that disappears for a user leaves a **tombstone**: a library the user left, an asset
  deleted or moved where the user does not see it, a dissolved stack, a deleted album, an asset
  taken out of an album. A client applies a page's tombstones before its rows; a library tombstone
  removes what the client holds in that library, an asset tombstone the asset's album entries.
  Tombstones are kept for 90 days; a cursor that needs pruned ones, or is ahead of the server, gets
  `410 resync_required` and the client syncs from the start.
- A photo the user hides is gone the same way, for them alone: a tombstone of the asset, and of its stack when it was
  the key photo. When it is hidden no more, its rows come again with that change. A client needs to know nothing of
  hiding for that; only one that shows files of the phone has to ask whether the server has them.
- The server packs a page with gzip for a client that asks for it, which makes it a seventh of the size: 50,000 photos
  are 10 MB instead of 70. A page holds no tokens or other secrets that its size could give away beside what somebody
  else wrote (BREACH).
- A server may be newer than its clients: they skip fields and kinds of tombstones they do not know.
- Changes from clients are **commands** (`POST /api/commands`) under a client-generated UUIDv7: favourite, archive,
  caption, stars, keywords, which file of a RAW pair to show, the key photo of a stack, trash, restore, delete for good,
  correct, reset and undo a correction of capture times and locations, set, turn, adjust, reset and undo the edit of
  photos, keep, rename and drop versions of one, create, rename, delete, fill and empty an album, undo filling and
  emptying it, and hide photos and undo that. A command over several assets applies to all or none. Applied commands are
  kept for 30 days: the same id with the same content answers with the first result, with other content
  `409 command_conflict`. A refused command changed nothing and may be sent again. This fits the persistent change queue
  of the apps. Before one of them sends an edit that waited for the server, it syncs once and refuses the edit if it
  would overwrite what a newer app set meanwhile; what comes in the moment between that sync and the sending is
  overwritten, and the history of the photo's edits on the server keeps it.
- **Conflicts:** fields are last-writer-wins in the order commands arrive. A delete wins over an
  edit: an asset in the trash refuses edits with `409 asset_trashed` until it is restored, while
  taking it out of an album, restoring and deleting it for good still work.
- **Shared albums** are not mirrored. Sync delivers a user's own albums with the entries whose assets are in their
  libraries, so an app that does not know shared albums shows its user no album of somebody else and none of the
  photos others added to theirs. To offer them, an app reads `GET /api/albums` and `GET /api/albums/{id}/assets`
  online, as the web app, the [Android app](#shared-and-smart-albums-on-android) and the
  [desktop app](desktop.md#shared-and-smart-albums) do: each album says whose it is and what the user may do, each entry
  whether its asset is in the user's libraries. Pictures of the others come from below `/api/albums/{id}/assets`. To
  show them offline without having read them, sync needs kinds of rows and tombstones of its own for them.
- **The number of what is in an album** comes from the list, what of it is the user's own from the sync and the queue, and
  each may be ahead of the others. So the list says as of which sequence number it is told (`asOf`), a command with which
  one it was done, and a page of the sync how far it came (both `seq`). A command up to `asOf` is in the count already, a
  list from before the one an app has is let go of, and what others have in an album is counted once for each list, when
  the sync has come as far. If the sync brought something and is further than the list, an app asks for both once more.
  All three are missing from an older server.
- **Smart albums** are not mirrored either, so an app that does not know them shows none and breaks nothing. To offer
  them, an app reads them online like shared albums; `smart` marks them and `criteriaGone` says that a criterion no
  longer holds. Counting what they show takes a while in a large library: `GET /api/albums?counted=known` answers
  without it, and an album that is not `counted` has a count nobody knows yet, not none. `GET /api/albums/{id}/criteria`
  answers the owner with the rule as it stands and what in it is gone, `POST /api/albums/preview` with what a rule would
  show, `GET /api/cameras` and `GET /api/keywords` with what there is to choose from; the commands are
  `createSmartAlbum` and `setAlbumRule`. A rule carries its version, so an app offers to edit only what it knows: 1, 2
  where it names a collection, 3 where it names stars or keywords, or 4 where it wants no stars or all of several
  keywords.
- **Collections** can be told from the local store: an asset says whether its contributor took it, which kinds of photo
  it is (`traits`) and when the user last edited it. An app that synced before these fields existed has them only for
  what changed since, so it syncs anew before it shows collections. A server that answers `GET /api/collections` with
  404 does not tell them. `collection-cases.json` in `crates/protocol` holds examples of what belongs to each, which the
  server and every client that tells collections itself are tested against.
- **Pins** are not synced: `GET /api/pins` tells them in their order, and a change moves the highest sequence number of
  the user, so an app asks again after each sync. A server without it answers 404. An app leaves out a kind it does not
  know. The commands are `pin`, `unpin` and `movePin`, each for one pin, so changes made offline on two devices both
  count. To move or take away what is gone, or put something before it, is no error.
- **Trips** are not synced either: `GET /api/trips` tells them, `renameTrip` and `setTripHidden` change them, and the
  highest sequence number of the user moves with them. A server without it answers 404. A trip names who was on it from
  when to when, so an app tells its photos from the local store, by who took them and when, to the second.
- **What photos show** is part of `traits` too. A server that recognises it answers `GET /api/collections/progress`, one
  without it 404. A photo recognised or corrected changes like any other, so the sync brings it. `setContent` corrects,
  and `GET /api/assets/{id}/codes` tells the QR codes of a photo with the trait `qrCode`. An app never opens what a code
  says by itself. What counts as the address of a page, its host and hidden characters are told by `crates/code-text` for
  the apps and by the web app itself, both tested against the same `cases.json`.
- A server-sent event stream (`GET /api/events`) sends the highest sequence number at which something the user sees
  changed, on connecting and whenever it moves; clients then pull. That includes invitations into the shared library, to
  the invitee and the members, suggested duplicates, to those who see them, shared albums, to their owner and members,
  and a user's contribution rules, album links and notices, to that user: they are not mirrored, so clients fetch them
  again. Changes the user cannot see send nothing, so no one learns when others are active. A user has at most 8 streams
  open. A stream ends when its session or device is signed out or its user disabled, else after 15 minutes, and the
  client reconnects.

## Media processing

- Thumbnails and previews with libvips (HEIC, AVIF, RAW through libheif and libraw), video posters
  and transcodes with ffmpeg, a thumbhash per asset. Sizes and formats are picked by what the
  clients decode fastest, not fixed here.
- **A RAW** shows the JPEG that its camera put into it where that is large enough for a preview. Otherwise it is
  developed by [`elea-raw`](#implementation) from what the sensor saw, which is dark and flat, and gets the light of
  the small JPEG that most cameras leave: one curve for the whole photo that spreads its tones as they are spread there.
  Without such a JPEG nothing tells how bright it is meant to be, so it is made brighter, by up to five stops, until a
  hundredth of one colour channel is white. Where `elea-raw` does not know the camera it stays as ImageMagick leaves it,
  also when a later version could do more. How a photo is developed is kept with the asset, so the preview, the editor,
  the edit and every copy start from the same picture, and no app has to know of it.
- Video plays from its **light version**, which starts at once everywhere: phones record at 50 Mbit/s and more, with the
  index behind the media data, faster than many a Wi-Fi brings it. The server makes it ahead for every video that is not
  light itself. The original stays a choice while a video plays, and downloads, shares and exports give it, unless the
  video is [trimmed](#trimming-videos).
- Work runs from a persistent job table, so a restart resumes where it stopped. Uploads and
  thumbnails for what a user just added come first, then the light versions of new videos, then the backlog, and the
  light versions of the videos that were there before last.

## Editing

Photos can be turned by quarters, mirrored, straightened, freed of leaning lines and cropped, freely or to a ratio.
Their light and colour can be changed by hand, with built-in looks and with presets, those of Lightroom included.

- **An edit is settings** kept with the asset, never a changed or an additional original, and mirrored like its other
  fields. `PhotoEdit` in `crates/protocol` defines what the numbers mean, down to the rounding, and `edit-cases.json`
  beside it holds examples that every client's drawing is tested against. Later settings are further fields; a client
  that finds one it does not know shows the server's picture.
- An edit always starts from the file, so quality is lost once however often it changes, and removing it brings back
  exactly what was there. In the shared library any member edits, for all; the last one wins.
- **A RAW stays on the picture it was edited on.** A photo that was edited before `elea-raw` developed it keeps its
  look, also when its edit is changed, copied, comes back from a snapshot or is reset. Those that nobody ever edited
  are drawn anew after the update, when there is nothing else to do. Where the first edit then arrives from a device
  that made it before, as the time in the id of its command tells, the photo gets its earlier picture back. An edit made
  after the photo was drawn anew is one of the new picture, even if the device was offline and still showed the old one.
- **The server draws it** in the media processes: thumbnail, preview and a JPEG in full size (quality 92 without colour
  subsampling, with the colour profile of the file and no other metadata). Edits come before all other jobs, and one
  starts even while as many run as may, unless the memory takes no more. Until an edit is drawn, and when that fails,
  the photo shows as before, which is the edit drawn last if there is one, and clients say so. Saving the edit again
  tries again.
- **The asset shows the edited picture everywhere:** its width, height and thumbhash are those of the edited picture,
  and the thumbhash is new with every drawing, so nothing stays in a cache. In the sync the picture also stands among
  the resources in the place of the file it is made from, so that apps that know nothing of edits show and save it. A
  thumbnail or preview with `?unedited=true` is that of the file.
- **What a client cannot read**, such as HEIC or RAW in most browsers, the server makes a JPEG in full size and without
  the edit: `GET /api/assets/{id}/unedited`, for those who get the original. The web and Android ask for it when
  somebody comes close to an unedited photo in the viewer or to one in the editor, and beside its edit, the desktop in
  the viewer and for the magnifier of the editor; what reads HEIC takes the file, as Android does unless the photo is
  too large for the chip of the phone. It is made once however many ask, turned upright, with the colour profile of the
  file and no other metadata, and lies in `unedited/` of the derived directory for a week, or until its photo is deleted
  for good. The storage page counts it among thumbnails and previews.
- **For editors** the server makes a preview of such a file in the colours it draws edits from:
  `GET /api/assets/{id}/unedited/preview`, in Display P3, made and kept as the one in full size. The other preview is
  always in sRGB, and what it has lost of a strong colour no setting brings back. A photo that is edited in sRGB
  answers with 204, as that one has all its colours.
- **What goes by the photo as taken:** faces and their boxes and recognised text, which only move along for display,
  search vectors, the finder of duplicates and everything about originals, such as the check before a phone frees space. No crop loses a
  face or has one detected anew; one cut away altogether has an empty box at the rim. When duplicates are merged, the
  kept photo takes over an edit if it has none and is of the same shape.
- An edited Live Photo is a still: its video would show what the crop took away. Without the edit it plays again. Of
  videos the beginning and the end can be [cut off](#trimming-videos), nothing else.
- **Copies and files:** an edit and its history go along when an asset moves or is copied into another library. A ZIP
  holds the edited picture as `NAME-edited.jpg`. An export holds the original and the edited picture, with the settings
  and the history in the sidecar and the tables of imported looks. Snapshots hold all of it, and a restored server
  draws the pictures again. The Immich import takes originals only.
- **An edit of a later version** the web app does not take for one of its own: it asks to load the page again.
- **The web app** edits from the viewer and the context menu (E), in the parts Looks, Crop, Light, Colour, Detail, Masks
  and Retouch, and turns a selection without the editor (R and Shift+R). Over a selection it also lays a look or preset,
  and the light and colour copied from one photo (C and V). It draws the edit itself while it is made; the server's
  picture is the reference. What it has drawn goes on showing after saving, in the viewer and on the tiles, until the
  server's picture has loaded. The same holds for turning, for the way back to the original and for undo; over a
  selection it draws the tiles on screen.
- **A closer look in the web editor** is there in every part but the crop: Ctrl and the wheel or two fingers zoom at the
  pointer, a double click goes to where each pixel of the photo is one of the screen, and back. The wheel, a drag beside
  the tools and any drag while the space bar is held move the photo. Beyond the size of the preview the editor reads the
  visible part of the file itself. That part is developed like the photo: maps, masks, vignette and grain go by its place
  in the whole.
- **The original is a key away:** O, or the badge of an edited photo, switches the viewer to the original and back, and
  shows it for as long as it is held, at the same spot as large as before. The editor has the same key. The original is
  the untouched photo where one arrived with an edit of a phone, otherwise the file the photo shows without the edit
  made here: of a RAW pair the one that is chosen, of a Live Photo the still. The untouched photo comes as a preview the
  server makes the first time somebody looks at the photo, so HEIC shows in every browser. Guests of a link have no such
  key.
- **Side by side:** Shift+O or the menu shows the original beside the edited photo on the whole screen, or above it
  where that shows both larger, as on a phone. They are zoomed and panned together: first each shows whole, and from
  twice that size on both show the same part at the same size, however the edit crops, turns or straightens it. With
  a perspective that holds for the middle of the photo. The edit
  of a phone does not say what it cut away, so there it is the same spot of both.
- **The desktop app** turns, crops, straightens, mirrors, corrects the [perspective](#perspective) and changes light and
  colour like the web app, with looks, presets and copies, over a selection and offline too, shows the history and has
  the same key for the original; see [Editing](desktop.md#editing). Presets are imported and sorted in the web app.
- **The Android app** crops, straightens, turns and mirrors with touch, changes light and colour like the web app and
  lays on looks and presets, over a selection as well, copies and pastes light and colour, all of it offline too, and
  shows the history; see [Editing on Android](#editing-on-android).

### Trimming videos

- **A trim is a start and an end** in milliseconds of the whole video, kept with the asset beside the edit of a photo
  and mirrored, undone and written down like one. The file stays as it is, and a second trim starts from it again. At
  least a second is left, or all of a shorter video. In the shared library any member trims, for all.
- **Two files** come of it, named by an id that is new with every trim. The *part to play* is cut exactly by encoding
  it anew as a light version, from the light one where that is there, a few seconds of work for a clip of ten seconds.
  The *part to download* copies the recording as it is, in its full quality, from the next key frame on, so it may
  begin up to one later than chosen; `downloadDelayMs` says by how much, and the apps when that shows. It is made
  when somebody first asks, answered with `not_ready` until then, and kept for a week. Where no key frame lies in the
  part, where more than a fifth of it would be missing, or where the recording cannot be copied, the part to play is
  the download too.
- **Nothing that was cut away is in either file.** A plain stream copy keeps the pictures before the start in the file
  and only tells players to skip them, so they are taken out, and every packet of the result is looked at before it is
  used. The download tells when it was recorded, not where nor by what, nor the offset from UTC, which hints at where.
  The other tracks that phones add, such as positions and motion, are left out, and so is what cameras write into the
  picture itself. The export gives the part with its offset, to the one it belongs to.
- **Until the part is made** those who may see the whole play it from the start to the end chosen. Guests of a link,
  people who see it through an album alone and the area of what a user hides get nothing but the part, so they wait,
  and if it cannot be made there is nothing for them to play. Saving the trim again tries again.
- **Everywhere as trimmed:** length, poster and thumbhash are those of the part, and the address a client plays names
  it, so no player goes on with a file of an earlier trim. A client that plays while the trim changes goes on at the
  same picture. What was found in the video, the search and the finder of duplicates go by the whole; when duplicates
  are merged, the kept video takes over a trim if it has none and is as long.
- **Files:** a ZIP holds the part as `NAME-trimmed.mp4`. An export holds the original, the part as `NAME.trimmed.mp4`
  and the trim with its history in the sidecar.
- Live Photos and motion photos are photos: a trim is refused with `not_a_video`.
- **The web app** trims from the viewer and the context menu (E): two handles over pictures of the video, the arrow
  keys for tenths of a second, I and O for a start and an end where it plays, and the history of all trims.
- **The Android app** trims what is backed up, from the viewer and the menus: the same handles, buttons for a start and
  an end where it plays, and the history. A trim made offline shows at once and is sent later. Without a connection a
  video whose file is on the phone plays from the start to the end chosen; one that is only on the server does not
  play. Sharing and saving give the part, wait while it is made and can be cancelled. Offline, or when it cannot be
  made, the app says so and never gives the whole video instead.
- **The desktop app** trims from the viewer and its menus with the keys of the web. A trim made offline shows at once
  and is sent later; playing needs the server, as for every video. An export gives the part under the same rules as on
  Android.

### Perspective

- **Two numbers** from -100 to 100, vertical and horizontal, show a photo as if the camera had not been tilted, 100 for
  30 degrees. So the lines of a building stand upright that was taken from below. The files of many photos do not say
  how wide their lens was, so every photo counts as taken with about 26 mm, the main camera of a phone: leaning lines
  get straight with any lens, only the proportions of a building are a little off for others.
- It comes first of all, in the photo as its file is displayed, before it is mirrored, turned, straightened and cropped.
  The sliders act on the photo as it is seen, whichever way it is turned. `perspective-cases.json` holds examples.
- **The crop** never shows anything beside the photo. It is as large as it can be in its shape, and grows back when the
  perspective goes. Each client fits it itself while a finger moves; `crop-cases.json` holds examples all of them are
  tested against, so the same sliders give the same crop everywhere.
- **The server draws it itself,** as its picture library has nothing for this that is sharp and needs little memory: in
  tiles, from the photo the confined process has decoded, each pixel with a filter that covers more of the photo where
  that gets smaller. Colour profile and bit depth stay. Photos without a perspective go the way they always went.
- **Faces and words** move along: the middle of a frame goes where the photo shows it, and its sides grow as the photo
  does there. The frame of a large face at the edge of a strong perspective fits less closely.
- **An app that does not know it** cannot take it away by accident: the server refuses an edit that does not mention the
  perspective a photo has, and the app says that the photo looks different by now. Setting everything back is no
  accident and works from every app. One that knows it always mentions it, as an empty one where there is none, but
  not to a server too old to know it, which would refuse the edit.
- **"Straighten automatically"** sets the angle and both numbers in one step by the lines in the photo, and all of them
  can be taken further by hand. What is upright runs to one point, which tells how the camera was tilted. A wall that
  nearly faced it is turned to do so. Where nothing is upright, a horizon tells the angle: a line across nearly all of
  the photo with the brighter side above. `crates/level` finds this on the device, without a model.
- **It rather does nothing than something wrong,** and says so. Enough separate lines have to agree by more than chance,
  within half a degree. A photo that needs more than 10 degrees, or half of what the sliders reach, was meant to be so.
  It knows nothing but lines: many slanted ones that happen to agree deceive it, as trunks may. A server without the
  perspective gets the angle alone.

### Light and colour

- **Settings:** exposure, contrast, highlights, shadows, whites, blacks, even light, temperature, tint, vibrance,
  saturation, a curve for all channels and one for each, hue, saturation and luminance of eight colour ranges, grading
  of shadows, midtones, highlights and everything, a look with a strength, texture, clarity, dehazing, a vignette with
  its midpoint, feather and roundness, and grain with its size and roughness. [Sharpness and noise](#sharpness-and-noise)
  belong to them too. What is neutral is left out, so an edit made before these existed means what it did.
- **One definition:** all but even light, the last five, sharpness, noise and [masks](#masks) say what happens to a pixel by its colour
  alone. `crates/color` defines that function and samples it into one table, 65 steps a side with a curve in front that
  puts the steps where the function bends. The server, and every client on its graphics card, only look pixels up in
  such a table, so they need no colour mathematics while they draw, and a look costs no more than a slider.
- **Colour space:** the numbers are linear light with the primaries of ProPhoto RGB and the white of D65, wide enough
  for Display P3. White balance multiplies light, and what rises above white is rolled off. Tone bends one
  curve that keeps hues; ranges, vibrance, saturation and grading work in Oklab, where grey stays grey. The result is
  brought back into the space of the photo, a wide one stays wide.
- **Exposure changes the light in front of the camera.** A photo is what the curve of the camera made of that light, and the
  curve brings the brightest down to white. So it is undone, the light multiplied and the curve gone through again, all in
  the same table: in a darker photo clouds, windows and sunlit water stay bright instead of turning grey, and a brighter
  one runs into white later. No file tells its curve, so `exposure.rs` in `crates/color` has one that is usual among
  cameras. Tests hold it to limits: down to −1.5 no skin of the Monk scale gets darker or paler than by plain
  multiplying, and no step of the slider jumps.
- **An exposure from before that stays as it is.** It multiplies the finished picture, and so does any without `"process":
  2` beside it. That is written with the first exposure of a photo, be it by hand, by the correction or on a mask, from
  `editing` 12 of the server on. From then on all exposures of the photo follow it, as those of the photo, its style and
  its masks add up, until the last of them is back at 0. So nobody who crops an older edit, or moves another slider of it,
  finds its light changed. A preset keeps the way it was made with, unless the photo has an exposure that adds to its own
  or lies on a mask. The built-in looks multiply. `process-cases.json` in `crates/protocol` holds examples.
- **From the sensor data of a camera file**, white balance and a darker exposure change the light itself, so that what
  burnt out in the camera's picture gets its colour back. An edit says so with `"raw": 1`, from `editing` 13 of the server
  on. The web, the Android app and the desktop begin to by themselves.
  - The camera's picture stays the picture, with its sharpness, its size and what lies on it. The light only tells by how
    much each place of it changes: `raw.rs` in `crates/color` fits a matrix, one curve and a small table to what the
    camera made of the light, once for a photo, and compares what these make of it before and after. So nothing changes
    until somebody asks for other light. A brighter exposure and all other settings work as they do without the data.
  - Where the sensor was full, the colour of the bright light around it says what is missing. A darker exposure keeps the
    colours of the picture up to where the camera made them paler, for the sake of skin.
  - The curve of a camera bends each channel on its own, so white that gets cooler would turn turquoise where blue has no
    room left, and white that gets warmer a greenish yellow. Close to white the hue is therefore that of the camera's
    colour after the same change; darker colours, skin among them, are as the camera would show them.
  - The temperature is that of any picture up to 25. Beyond, its steps get longer, and 100 is as much as 180 would be, so
    that a photo taken with the white of daylight under a light bulb is right at about 75. The tint is the same.
  - The data is developed in half its size and laid under the picture by `light.rs` in `crates/media`. Of the light around
    a place that counts which fits what the picture shows there, or edges would get fringes. An editor gets it as a PNG
    as large as the preview, whose numbers are the logarithm of light; a pattern of one step hides that they are few,
    which a JPEG would round away.
  - Cameras that brighten areas on their own, as phones do, cannot be followed: their skies get spots. How far the areas of
    the fitted picture are from the camera's tells, and beyond a limit the photo is not edited from its data.
  - What was found for a photo stays in the table `light_origins`, by the hashes of the RAW and the picture and how
    that was developed, so that an edit looks the same whenever it is drawn, and goes back with a snapshot. That the data is of no use is kept as well.
  - The first editor that asks with `GET /api/assets/{id}/sensor-light` has the light made, for those who may edit the
    photo, and works as without it until then. The light lies in `unedited/` like the preview for editors, for a week.
  - Light that comes while someone edits is used at once if nothing asks for other light yet. Otherwise it takes over once
    no slider is held and no field is written in, as one step of the history with the temperature that does the same, and
    an undo leads back. What was asked for in an edit from before stays with the picture.
  - Only an edit that asks for other light says so, and only one that did not ask for any before begins to: what was made
    of the picture stays with it until all of that is back at 0. Nobody is asked, as an edit that changes nothing looks
    the same either way.
  - Nothing is refused and nothing fails for want of the data. An edit whose data is missing or turns out to be of no use,
    be it while it is drawn, starts from the picture from then on, with all states of the photo before it and the
    temperatures that do the same there. They do so for good, or a later version that can use the data would change them.
    An original that is damaged or out of reach is no answer, and is tried again.
  - Looks and presets have the temperatures of a picture, so that one does the same to every photo; saved from a photo
    that starts from its data, a temperature ends at 100 of these. What is copied from one photo to others says what it
    starts from: those with a RAW do so as well, the others get the temperature that does the same.
- **White balance from the photo:** a pipette beside the temperature has the next tap on the photo say what is grey, and
  sets temperature and tint so that it is. `Patch` in `crates/color` measures an area a 75th of the longer side wide, in
  the photo as its file is but for its spots, whatever light and colour are set, so a second tap there changes nothing.
  Channels at their upper end do not count, nor does what differs from most of the area, such as a dust grain or an
  edge. Dehazing, even light, a look or a mask over the place may still give it a colour.
- **It says so where a place is no use:** too bright, too dark, or a colour that white balance cannot make grey. Skin
  cannot be told from grey in a warm light and is taken for that, which one undo takes back. `pick-cases.json` holds
  examples, so a tap finds the same numbers in every client.
- **A colour can be changed on the photo itself.** Behind an icon in the colour ranges, a drag up or down changes the hue,
  the saturation or the luminance of the ranges that lie where it began: that with the largest part in the colour there,
  and its neighbour in proportion once that has more than 15 % of it. The colour counts as it comes to the ranges, after
  white balance, light and curves, so what they do themselves never leads to others. A tap only shows the sliders of the
  range, and those reach everything the drag does.
- **Even light** brightens dark areas and darkens bright ones, which goes by the place of a pixel and comes before the
  table. A map of at most 256 cells a side tells how bright the area around each place is, sharp at edges, so no light
  bleeds around a person. A dark area without any differences in it, such as an outline against the sky or a night,
  stays dark. The map is of the whole photo, so a crop changes nothing in it, and the light is the same in every size.
  It is off unless someone moves its slider: no style and no correction chooses it. `even-cases.json` holds a picture
  and what becomes of it.
- **Texture, clarity and dehazing** come before the table too, and go by a second map of the whole photo with at most
  512 cells a side, beside one of fine differences with at most 2048. Clarity strengthens or softens how far a pixel
  is from the area around it, texture the fine differences alone. Neither draws a halo at a hard edge, as the areas end
  there. Dehazing takes away as much of the colour of the haze as lies over each place, never all of a channel, so that
  shadows do not drown, and leaves what is as bright as the haze, so that the sky keeps its gradient. A photo without
  haze hardly changes. Below 0 it adds haze everywhere alike.
- **Skin** gets half of what texture and clarity add and all of what they take. It is told by its hue, not by how light
  it is, and where the shade leaves no hue by the skin around it. Tests ask for the same in all ten tones of the Monk
  scale, in warm and in cool light too.
- **The vignette** comes after that, on what the crop leaves, however the photo is turned. `detail-cases.json` holds
  what becomes of a picture by these four. No correction chooses them, and a preset brings them only if it has them.
- **Grain** comes last of all and lies on what the crop leaves, too. Its size is a part of that picture, so every copy
  of it has the same grain and a thumbnail shows less, as if the photo had been made smaller. It is a fixed pattern of
  random numbers under smooth bumps, one in each of 900 to 3600 cells along the longer side: the same whenever it is
  drawn, without an edge, a tile or a direction. All channels move alike, so it has no colour. It is strongest in the
  middle tones and gone in black and white. Roughness mixes in clumps 2.6 times as large. `grain-cases.json` holds
  examples. With much of it a JPEG takes up to three times the space.
- **A server says** in `GET /api/server` which settings it draws (`editing`), for the apps, which may be newer
  than it. They hide what it does not draw, but keep it in a photo that has it. Until the server's picture is there they
  draw all of it themselves, a bright vignette over colours beyond sRGB a little differently: they lay it over a
  picture that is in sRGB already.
- **Dragging stays smooth**, as the pattern of the grain is found once for a size and a roughness, in the background,
  and only its strength changes with the slider. No editor shows grain while cropping: it lies on the crop, which
  changes meanwhile.
- **How exact the table is:** 99 % of all colours are less than 0.2 hundredths of the Oklab scale from the function
  itself. Only strong brightening of dark photos reaches 1.1, up to one of 255 steps in greys. Gradients as in skies
  show no steps that the photo does not have.
- **The web app has the function in TypeScript.** The crate as WebAssembly would be a download before the first slider
  moves, unlike `crates/web`, which few ask for. What keeps them together is `crates/color/cases.json`: settings and
  colours with what comes out, which the port is tested against to a millionth.
- **The desktop and the Android app have the crate itself.** `crates/editing`, on top of it, is all of an editor but its
  controls, the store and the network. The Android app reaches it through `crates/android`, which is built for 64-bit
  processors only, so Android refuses the app on others.
- **Editors work on the preview,** at most 2048 px, so a photo costs the same whatever its size. A photo with colours
  beyond sRGB opens with the preview in sRGB and is then drawn from the [one for editors](#editing) in Display P3, as
  the server draws it. What comes out is shown in sRGB, by the numbers of `shown-cases.json`, as in the server's
  previews. One picture takes the place of the other only while no control is held. A server that has none, or a browser
  that cannot read out Display P3, leaves the photo in sRGB, and nothing is said of it.
- **In the web app** the tiles of looks and of the history stay in sRGB. Without WebGL2 the processor draws, more slowly.
- **Looks:** fifteen, eleven in colour and four in black and white. They are settings as anyone could make them, with
  names of their own in both languages.

### Sharpness and noise

- **Three amounts:** sharpness, noise and noise in colour, from 0 to 100. Sharpness has a radius in pixels of the file
  and a protection of smooth areas beside it. The server and all apps draw them. An app on an older server shows none,
  and sends those a photo has all the same: that server refuses the edit rather than losing them.
- **One definition:** `crates/detail` has it, without dependencies, for every client and the server. `cases.json` in it
  holds a picture and what becomes of it.
- **Before light and colour, after retouching:** the noise is that of the file there, and lifting shadows does not
  lift it. Grain comes last and stays.
- **Noise is told from structure** in blocks of 8 x 8 pixels that overlap: grain is weak in all of their frequencies, a
  hair or an edge strong in few. More of it is taken in the dark, where cameras have more, so that no tone of skin
  keeps more noise than another. Amounts mean the same in every photo and do not go by what is in it.
- **Sharpening** goes by the light alone, so edges get no coloured rim, stops shortly beyond the brightest and the
  darkest neighbour, so they get no halo, and spares areas with little contrast, such as skin and sky.
- **In parts:** the server draws tiles from what is around each, the same bits as the whole. 50 megapixels take 2.7 s
  with four threads and 170 MB, 6.5 s and 50 MB with one, and those without these settings nothing.
- **The web app has the crate as WebAssembly,** 34 KB, read with the first of these amounts. Up to four workers of its own
  draw tiles of 768 pixels: 55 ms each in Chromium, 65 ms in Firefox. The preview of a larger photo follows once a
  slider rests; what was read of the file for a close look follows at once.
- **A magnifier** shows what these amounts do, which cannot be judged in a photo that is smaller than its pixels: a part
  of it, each pixel one of the screen, from a slider is held or moved by key until three seconds later. It begins where
  the photo has the most contrast near the middle, a click on the photo puts it elsewhere, and holding it shows the photo
  without these amounts. It lies beside what it enlarges and never over it. If the full size cannot be had it says so,
  and the sliders work without it.
- **Android calls the crate** on up to four threads outside of the interface, in tiles of 384 pixels that take 70 MB
  between them however large the photo is. Once a slider rests, the preview and what was read of the file follow. When
  the memory is not enough for that they stay as they were, and the magnifier still shows the amounts. A picture that
  the phone draws itself without the server is a small one, in which strong amounts look a little softer than in the
  server's.
- **The magnifier of Android** keeps clear of the finger as well, which may turn the setting on the photo: a tap puts it
  elsewhere, and holding the photo shows it without its amounts. It shows no grain. A screen reader hears nothing of it,
  as it is for the eyes alone, and has the sliders in full. For a file that the phone cannot read it needs the server,
  and says so without one.
- **Strong amounts cost fine structure:** hairs and pores go once they are weaker than the noise, and at the highest
  sensitivities edges get small steps.

### Masks

- **A mask gives a part of a photo light and colour of its own:** exposure, contrast, highlights, shadows, whites,
  blacks, temperature, tint, saturation, texture, clarity and dehazing, on top of those of the photo. It is a gradient, a
  circle or strokes of a brush, may be inverted, and a brightness range and a colour can narrow it. Inverting turns only
  the shape, never what narrows it. A photo has at most eight.
- **Further shapes** add to a mask or take away from it, one after the other. One that takes away and is inverted leaves
  the mask only within it, so there is no third kind. Each may be inverted and has strokes of its own. Together they are
  one map as that of a single shape, so drawing a photo costs no more. The steps are those of that map: they are joined as
  whole numbers from 0 to 255, everywhere alike, so a shape that moves is joined with what is kept of the others, and
  nothing changes when it stops. Inverting the whole mask inverts the first shape and turns adding into taking away,
  which gives exactly the rest.
- **Ranges narrow all of a mask,** and each may be inverted: everything but this colour, or but what is so bright. There is
  none that adds to a mask; two masks do that.
- **It lies in the photo as its file is displayed,** in parts of the longer side, so it stays on what it was made for
  whatever is cropped, turned or straightened later.
- **Its sliders are those of the photo.** A mask over all of a photo does the same as moving the sliders of the photo as
  far, with its look, and no two add up beyond the end of a slider. Where masks meet, what each changes adds up, so
  their order does not matter. Each has a colour table of its own; what depends on the place is worked out once, with
  the amounts of the photo and all masks there.
- **The brightness range** goes by the file, not by what the edit makes of it, so no slider moves it. It asks how bright
  the brightest thing right around a pixel is: judged by itself, each twig in front of the sky would be left out. A
  guided filter carries that to the edges of the photo itself in every size, so nothing shines around a roof, also at
  200 megapixels. `mask-cases.json` in `crates/color` holds examples of all of this.
- **A colour tapped in the photo** narrows a mask, too, with a tolerance. It goes by the file and to the edges as the
  brightness range does. What counts is how red and how yellow a surface is for how light it is, in Oklab, so that
  its shaded side belongs to it as well; along its own colour, from pale to vivid, others may differ twice as much as
  across. On photos of people a tap with the tolerance it begins with, 40, takes about 95 % of light skin and 87 % of dark
  skin, less where a cool light shines on it. A lower one leaves out more of dark skin than of light. In return it takes
  part of a white wall behind pale skin, for which there is the slider. What is almost black has no colour that could be
  told, and nothing tells two things of the same colour apart. What this needs is worked out only for a photo with such a
  mask, and takes some 10 MB however large the photo is.
- **The subject of a photo** is a shape, too. The edit names a map by its hash: a small picture in grey that the server
  keeps with the photo, bright where the subject is. One that was not found in this photo is refused. It tells roughly
  where the subject is; a guided filter by all three colour channels carries it to the edges of the photo itself in
  every size, down to single hairs. By brightness alone a glow would be left between things that are equally bright.
  What is nearly all or nearly nothing becomes that, else folds and highlights next to an edge would show in the mask.
- **A mask with a subject is worked out twice,** with nothing of the subject and with all of it everywhere, and each pixel
  lies between the two by how much of the subject it is. So strokes, further shapes and inverting do the same as with any
  shape, while the edge stays that of the photo. A subject that is in a mask twice is the same in both places: with itself
  it is itself, and without itself nothing, also in soft hair.
- **The sky** is a subject of its own. A mask that names its map says so with `kind: "sky"`; without a word, a map is of
  what the photo is of, as in every edit from before. The server keeps what each map shows and refuses one that is named
  as the other. A mask is of one subject at most, as its two workings lie between nothing and all of one, and the masks
  of a photo together are of two. Several masks may share a map. All apps offer it but the one for iOS, which leaves such
  an edit, or one of two maps, to the server.
- **One person of several** is a subject as well, with `kind: "person"`. Two persons of a photo are two maps, so a mask
  is of one of them, and what tells them apart is the map. Nothing says who it is. All apps offer it but the one for iOS,
  which leaves such an edit to the server.
- **Everyone in a photo** is a kind of its own, `kind: "everyone"`, with a map of all persons together. Said to be a
  `person`, it would pass for one of them: all but them would be "everything but person 1", and a lost map would be
  looked for among those of single persons. For somebody alone there is no such map, as theirs is the same.
- **Under a photo of another shape,** such as one that was cropped on a phone since, the map stays where it is in parts of
  the longer side, as all shapes do. Sides that are off by a hundredth count as the same, as they do when a duplicate takes
  over an edit.
- **Without one of its maps** or with a damaged one the server does not draw the edit at all: the photo shows what it
  did before, and the edit says that it failed.
- **Subject and background:** a shape that stands for what is all around the subject is called the background where it is a
  mask of its own or added to one. Taken from a mask, and as what a mask is only within, it is always the subject.
- **Copying light and colour**, a look, a correction and a preset leave the masks of a photo alone, and what is copied
  has none. Only setting everything back takes them away. As with the perspective the server refuses an edit that does
  not mention the masks a photo has.
- **Limits:** 7 further shapes in a mask and 24 shapes in all masks of a photo, 100 strokes in a shape and 3000 points in
  all strokes of a photo, which is about 35 KB. The history keeps of each step only the masks, shapes and strokes that
  changed.
- **What an app does not know of a mask** it never draws or changes: it shows the picture of the server and turns or
  resets the photo at most. A server knows further shapes and inverted ranges from `editing` 10 on, subjects from 14 on,
  the sky and a second map from 15 on, persons from 16 on, and everyone together from 17 on; an older one refuses them.
- **The web app** adds a gradient or a circle in the middle of what the crop leaves. Handles, lines and the arrow keys
  move the shape over the photo, and a small picture in the list shows where each mask is. An eye lays its area over the
  photo in red, which also shows while the shape or what narrows it changes and goes as soon as a slider changes
  light or colour, as nobody could judge that under it.
- **Further shapes in the web app** come from the same plus: first whether they add, take away or leave the mask only
  within them, then their kind. The list shows the shapes of the chosen mask once it has several. The photo has handles
  only for the chosen one and thin outlines of the others. Delete removes the chosen shape, and with the first one the
  whole mask, as the others are only something in relation to it.
- **The subject in the web app** comes from the same plus, and so does the background, which is all but the subject. The
  server is asked once for a photo, whose further masks take the same map. Looking for it can be given up, by undoing as
  well, and nothing is added while a slider is held or a field is written in. A shape that is looked for is dropped when
  another mask is chosen, and holds saving, as the mask may do something already; a mask that is looked for does not.
  Neither has handles; the brush and all else about a mask work as on other shapes. Where admins have not turned this
  on, only they see where to do that. If the map cannot be loaded, the editor says so in place of drawing anything else.
- **The sky in the web app** is found in the same way, as the sky or as everything but that, where `GET /api/server`
  says that its models are there. What may go wrong is told of the sky and not of a subject. Masks that a photo has of
  it can be changed without the models, and further ones take their map. A mask of the subject takes no shape of the
  sky, nor the other way round, and a photo no third map; the entry in the menu says why. Where only the models for the
  sky are missing, admins see where to download them.
- **Improvements** are masks at a touch, one of the sky and beside it one of the persons or the subject.
  `improvements.json` in `crates/editing` holds the one or two masks of each at full strength.
  - **Of the sky:** "Bluer" deepens its blue and leaves clouds alone, "Dramatic" brings its clouds out and leaves alone
    what was lost in white, and "Evening light" has all but its blue glow and some of that fall on the rest of the
    photo.
  - **Of persons or the subject:** "Brighter" gives them light, "Stand out" a little of it while what is around gets
    darker and paler, and "Rest in grey" leaves colour to them alone. In a photo with several persons it is for all of
    them or for one. That of all goes over to one and back, as a mask of its own would not fit beside that of the sky.
  - **An edit does not say that it has one.** It is told by its masks, which have exactly the values of a recipe at a
    strength from 1 to 100, in two decimals. So every app and server draws it as any other edit, and as soon as somebody
    changes one of its masks by hand they are masks like all others. What a recipe does never changes once it is
    released; a better one gets another name.
  - **On the light of a sensor** the temperatures are laid on as those of looks are, so that a RAW is as warm as a JPEG.
    When such an edit goes back to the picture of the camera, its temperatures are worked out anew. The improvement is
    still told then, unless the photo has a temperature of its own: the picture stays the same, but the masks are only
    masks.
  - **What suits a sky** goes by its colours in the unedited photo: how light it is, how colourful, how much of it is
    blue, warm or lost in white, and how far its lightness is from the even change of a clear one, which tells clouds.
    None is offered for a white sky, for a dark one at night and for one that glows already, "Bluer" not without blue,
    "Dramatic" not without clouds, "Evening light" not where all is blue or would turn green. The paler a sky, the
    stronger "Bluer" begins, and the lighter, the stronger "Dramatic". The limits were set by looking at 178 skies, most
    of them from the research set ADE20K, whose photos are not part of the repository.
  - **What suits somebody** goes only by how much darker they are than what is around them, in the median of both.
    Nothing says how light skin should be, so the same rule holds for everybody: who is as light as the surroundings
    gets the same light to begin with, 35 %, and who sits before a window up to 70 %. Without colour around them there
    is no "Rest in grey", and without surroundings nothing but "Brighter". This was looked at in 90 photos with light
    and dark skin and with groups of both, most of them from the research set COCO, which are not part of the repository
    either.
  - **What looks bad:** "Rest in grey" forgives nothing. What somebody holds loses its colour, and so may a tie in the
    wind, fingers in front of something and persons the model is not sure of, such as those mirrored in a window or a
    crowd far away. "Stand out" turns snow and white walls grey, with a light seam around hair.
  - `improvement-cases.json` holds examples of laying them on, telling them and choosing among them for the web app,
    which works out the same by itself.
- **Improving the sky in the web app** has its place on the first page of the editor, where chips choose between the
  whole photo with its looks and the sky. A tile replaces the one before, the same one again takes it away, and each tap
  and each drag of the strength is one step to undo. The look and other masks stay, those of the sky as well. From there
  one goes on with the masks themselves. What does not suit the sky is left out, with a sentence why; what a photo has
  is always there.
  - **The search begins by itself** once the editor shows the photo, for the sky alone, and nobody has to wait for it.
    It is given up when the editor closes. What goes wrong is said only to those who choose the sky, which tries once
    more. Masks of the sky that a photo has tell where it is without a search, and what was found serves new ones.
  - Where the selection of subjects is off, admins see where to turn it on, and everyone else sees the looks alone.
- **Improving persons in the web app** works as with the sky, beside which their chip has its place. The server is asked
  for them once it is done with the sky, or right away when somebody chooses them. Cut-outs choose between all and one
  of them, and what was made of one goes over to the next as one step to undo. A server that does not know masks of
  everyone offers them one by one. Masks made by hand may take both places that a photo has for maps: then only who has
  one can be improved, or nobody, and the editor says why.
  - **Without anybody in the photo** the chip is called "Subject". As the server takes long to find that, it is looked
    for only when somebody chooses it.
- **Persons in the web app** are two further entries of that plus, one person or everything but one. The server is asked
  for all of them at once, and then one is to be chosen: each is tinted on the photo with a letter, from left to right
  as it lies there, and the panel has a cut-out of each, of somebody tall the head and shoulders. A tap on either takes
  them. The pointer and the focus show on the photo who a cut-out is, the arrow keys go through them, Enter takes one and
  Esc ends the choice alone, as leaving the masks does. That masks can be of two selections at most is said there before,
  and when there are two already, only persons with a mask can be chosen. Without at least two persons there is nothing to
  choose: for one, the editor points to the subject. Masks are numbered by person, so "Person 1" and "Everything but
  person 1" are about the same one, in the order they were chosen. The choice has letters, so that no person has two
  numbers.
- **The brush** in the web app begins a mask with its first stroke, or paints and erases on any other shape. It has
  a size on the screen, so a closer look makes it finer. While a stroke is drawn only the cells around it are worked out
  and shown in red; light and colour follow when it ends. It keeps no more points than tell where it went, to 3 % of its
  radius, and is dropped when it was only the first of two fingers. Undo takes it back. In every app painting adds to
  what shows and erasing takes from it, also where a shape is inverted. On a shape that takes away, or that the mask is
  only within, painting adds to that shape.
- **While a slider moves** the web app draws masks with tables of 17 steps a side, else of 33, and works out only what
  changed: the area of a mask that moves, the table of one whose slider does. Without WebGL the processor draws the
  same, smaller.
- **The Android app** has them as an own part of the editor, described [there](#editing-on-android), if the server is new
  enough to draw them.
- **The desktop app** has them as a part of its [editor](desktop.md#editing) too, and draws photos with masks offline.

### Retouching

- **A spot shows another part of the photo** in place of a pimple, a piece of dust or a cable. It is a stroke of one to
  twelve pieces, each with the way to a patch of its own, as what lies behind a long cable changes. For a person it is
  one thing: chosen, moved and removed as a whole.
- **The patch is fitted** to what is around the spot, by the difference in colour along a line around both. Something
  else that begins there, an eye or the edge of a roof, hardly counts, and what another spot covers not at all. The grain
  stays as strong as beside it. A spot can also copy its patch as it is.
- **One definition:** `crates/retouch` draws, looks for patches and says what is to be drawn again after a change;
  `cases.json` in it holds examples. It is meant for every app, as WebAssembly in the web app, and has no dependencies.
  Which places count never depends on how many pixels there are, so a preview shows what the photo gets.
- **All spots show the file,** never what another spot made of it. So there are no chains, any part of a photo is drawn
  alone and all of them at the same time. After a change only the spot itself and those right beside it are drawn again.
- **First of all:** spots come before light and colour, masks, turn and crop, and lie in the photo as its file is
  displayed. The light behind a RAW gets the same ones, or what they cover would come back with it.
- **Where the patch comes from is kept** in the edit. Apps may find different ones, and a better search changes no photo
  that is already retouched. The search also says how badly a patch fits, so that an app can warn of a spoilt eye.
- **Limits,** which the server checks: 100 spots, 200 pieces and 3000 points in a photo, a radius of up to a twentieth
  of the longer side, and strokes of at most 20 longer sides together, which bounds how long drawing takes.
- **Copying light and colour**, a look, a correction and a preset leave the spots of a photo alone, as they do its masks,
  and the server refuses an edit that does not mention them.
- **The server** draws them in files as it does everything else, up to 200 megapixels with little memory.
- **The web app** draws them in its editor, from the preview or, close up, from the file. The photo shows at once and its
  spots as soon as they are drawn, a third of a second later for a hundred. A module of its own does that in a worker,
  loaded only for a photo that has spots. It is told which parts of the photo it needs and gets just those.
- **The desktop app** has them drawn when its editor opens, and draws them itself in what it shows of an edit that the
  server has yet to draw. Its editor looks at a preview, so nothing is drawn anew close up.
- **The Android app** shows the photo at once as well and draws the spots on its preview and on what it reads of the file
  close up. What they show of the rest of the file is read for them in few pieces, as each takes reading all above it.
- **The tool** is a part of its own in every editor, if the server is new enough. A tap sets a spot and a stroke covers a
  cable, both as large as a slider says. What they are to show is looked for in a copy of the preview with 1024 pixels
  a side, off the main thread and one after the other, so the next spot can be set meanwhile; saving waits for all. Only
  what was found is a step of the history, so an undo takes back a search before anything else.
- **The chosen spot** has a line around it and a dashed one around what it shows, and both can be dragged: its source to
  show something else, the spot itself to cover something else, for which a patch is looked for anew. The others are
  dots, and a tap on one chooses it. A stroke that begins on a dot is another stroke. An eye takes all marks away, and
  so do comparing, the full screen of a phone and a slider that moves.
- **It warns and never refuses.** A patch that may not fit is said in the line that else tells what to do, as is that
  nothing fits or that a photo takes no more; the next action takes it away. Two of three warnings are about something
  that looks fine, so none is a dialog.
- **Comparing** in this part shows the photo without its spots, in all others with them.

### Red eyes

The server and all apps draw them, with the same rules and to the same picture.

- **One tap on an eye** is all it takes. `find_eye` in `crates/retouch` looks around it for a round thing clearly
  redder than what is beside it. How red it is says little, as skin in candlelight is redder than a pale pupil in
  daylight, and most pupils in photos are pale. So around it there also has to be an iris: a colour that is no mixture of
  the pupil and what is further away. A red dot on skin has none.
- **What was found is kept:** place, radius and how red a pixel is at least that changes (`eyes`). Apps draw from these,
  and a better search changes no photo. `cases.json` holds examples.
- **Drawn** pixel by pixel after the spots and before everything else, from `editing` 11 on. What glows more
  than the limit loses the red beyond it and gets darker the more it glows, so that no red rim is left and a brown iris
  stays. Fully dark is red as green and blue say, and all that a third darker. A glint is not red and stays. Outside the
  circle and below the limit nothing changes, which is what keeps skin as it is.
- **When nothing is found** nothing changes, the tool says so and what to try, and there is no setting by hand.
- **The tool** is a third choice beside healing and copying, if the server is new enough. The result shows at once, with a
  ring around the pupil to take it away again or to drag it to another one. Where the ring is dropped is searched like a
  tap; with no pupil there it stays where it was. A pupil that is already corrected is chosen, never darkened twice.
- **How far around the tap** it looks depends on what is on the screen: 10 pixels for a mouse, 20 for a finger, at most
  0.03 of the longer side. So a tap from close up is a precise one.
- **Every app searches** the preview first, by the rule in `EyeSearch`. A pupil less than 8 pixels wide there, or none, is
  looked for again in the part of the file around the tap, even if that is no larger, as a preview has lost some colour;
  for HEIC and RAW in the large picture that the server makes of them. Where the file cannot be had, what the preview
  shows has to do. In a browser that cannot draw in Display P3, and until the preview with all colours is loaded, the
  limit of a photo with more colours than sRGB comes out a little too high, which leaves more of the red rim.
- **Checked on drawn eyes:** ten tones of skin, four lights, exposure, noise, colour kept for every fourth pixel, half
  closed lids, glasses, the edge of the photo. Of 1,800 found ones a single one changed skin, two pixels by less than a
  step of 8 bits.
- **Checked on photos,** 30 clearly red pupils at least 7 pixels wide in 14 photos taken with a flash: 24 were found with
  a tap on them and nearly as many with one 10 pixels beside. Half of the photos were kept back until the search was
  done; of theirs it was 11 of 14. Two more came out too large, before a brown iris that is hardly less red. It misses
  pupils in bluish light, very pale ones and those so bright that they are orange or white and not red. Below 7 pixels it
  is unreliable: it may miss the pupil or take the iris along.
- **Tapped elsewhere,** it may take other round red things for a pupil, such as a button, a lamp or a finger before
  something dark. A pupil wider than about a fifteenth of the longer side is not found.
- **Not for animals:** a search for eyes that shine yellow, green or blue found a third of them and took blue, green and
  brown human eyes for some.
- **Limits,** which the server checks: 100 eyes in a photo, a radius of up to a twentieth of the longer side. As with
  spots, copied light and colour, looks and presets leave them alone, and the server refuses an edit that does not
  mention them.

### Styles fitted to the photo

A look or preset is made for a well exposed photo of usual colours. On any other it would drown shadows, blow out
lights or colour skin. So a style, which is either of them, is fitted to each photo it is laid on.

- **The result is settings**, found once when the style is laid on, stored and editable like any others. `corrected` and
  `fitted` in `crates/color` find them from the thumbnail, for the web on the server, on the desktop in the app. Over a
  selection every photo is fitted on its own, which is what makes a series look like one.
- **First the correction:** exposure, contrast, the ends of the scale, white balance and vibrance, only as far as the
  photo lacks them. A photo that is meant to be dark or warm stays so: night, sunset, a scene of one colour. A strong
  teal or magenta is taken for the colour of the scene, never of the light. The correction can also be had without a
  style.
- **Then the style:** its change of light, contrast and colour is aimed at instead of its numbers. At least nine tenths
  of its own change of colour are kept, unless that harms skin, makes strong colours glow or loses light or shadow.
- **Skin** is told by its colour alone: a narrow range of hues, of medium strength, that covers part of the photo. The
  correction leans pink skin a few degrees to gold and lets light skin glow a little; dark skin keeps its lightness and
  becomes richer. Wood, sand and food of the same colour are taken for skin where the photo is not warm all over;
  faces in strongly coloured light are not recognised.
- **Strength** goes from the photo as it was to all of the style, `Adjustments::towards` in `crates/protocol`, tested in
  every client against `towards-cases.json`. What is the same without the style and with it stays so at every strength.
- **Kept beside the edit** are the style, its strength, what light and colour are without it and with all of it. So the
  strength can be changed later, another style takes the place of the first instead of adding to it, and the user's own
  corrections stay under both. What the user then sets by hand is set in both, so it stays exactly so at any strength
  and under another style. In an edit from before this the look counts as a style laid on exactly, all else as made by
  hand; its picture stays.
- **Exactly as it is** a style can be laid on, too. Light and colour copied from one photo to others are always exact
  and take their style along, so its strength can be changed there as well.
- **In the editor** the correction heads the looks as "Auto". Each tile shows the photo with all of its look, and the
  strength appears with the one that is chosen, always at 100 % to begin with. While the server cannot be reached or
  the photo is not ready, styles are laid on exactly and the editor says so. A wand beside the collection says whether
  the chosen style is fitted, and switches it.
- **Over a selection** the clients send a style in batches of 100 photos, which are one change to undo. Photos without a
  thumbnail are left out, named, and can be tried again.

### Presets

- A preset is light and colour under a name, never a crop or a turn. It belongs to a user, who imports, saves, renames,
  sorts and deletes it. Applying it copies its settings, with a strength from 0 to 100 % and fitted to the photo, so
  what becomes of the preset later changes no photo.
- **In the shared library** the settings, the name of what was applied and the table of an imported look belong to the
  photo, so every member sees, keeps and copies the result. The preset itself and the list it is in stay private.
- **Files:** `.xmp`, `.lrtemplate`, DNG with settings in it, `.cube` tables (1D and 3D), and ZIPs of these, up to 64
  MiB each. All are untrusted. XML with a document type is refused, so there are no entities to expand. Of a
  `.lrtemplate` only literals are read, of a DNG only the packet with the settings. Names in a ZIP are shown and never
  used as a path; the number of its files and what they unpack to are limited. A number out of its range refuses the
  preset.
- **From Lightroom** come the basic sliders of the process of 2012 and later, the point curves, the colour ranges, the
  mix of black and white, split toning, colour grading, relative white balance, texture, clarity, dehaze,
  sharpening, noise reduction, and the vignette and the grain of the cropped photo. Of sharpening and the noise in
  colour only what goes beyond Lightroom's own 40 and 25 is taken: those are for raw data, and Elea starts from the
  picture of the camera, which has had as much. The parametric curve is approximated by points. Not taken are Adobe's
  profiles and the tables in them, masks, the detail, contrast and smoothness of sharpening and noise reduction, lens
  corrections, calibration, white balance in kelvin, which needs the raw file, and the sliders before 2012. Each preset
  lists what it had of those, in the result of the import and later. A file with nothing usable is refused with the
  reason.
- **Importing a file again** adds nothing the user has already. A preset from before Elea drew a setting takes it over
  then, if that is all it lacks. How its exposure changes light is none of those: an old one stays.
- **How close it comes:** the sliders do the same kind of thing with a similar reach, following what Adobe documents
  and what can be seen of it. The formulas are not public, and nothing here was compared with Lightroom itself. Expect
  small settings to look alike, strong highlights, shadows and colour ranges to differ, and presets built on a profile
  to miss that part. With photos before and after a preset, `ELEA_PRESET_PAIRS=<folder> cargo test -p elea-server pairs
  -- --ignored --nocapture` measures the difference (see `crates/server/src/presets/pairs.rs`).
- **Tables** of imported looks are kept by the SHA-256 of their content, once however many use them, as long as a
  preset or an entry in the history of a photo does. `GET /api/luts/{sha256}` gives them to those who have such a
  preset or see such a photo. A user has at most 5000 presets and 128 MiB of tables.

### History

- **Every edit stays in the history of its photo,** without an end date: what was saved, turned, copied, applied, reset
  and undone, when, by whom and with which settings. It begins with the original. Going back is a new edit with earlier
  settings, so whatever came since remains. A reset is an entry like the others.
- **The steps in the editor are saved with the edit,** one for each change; a drag is one. An edit brings at most 200,
  and a photo keeps 1000: beyond that, every other step of the earlier edits is left out, never what was saved.
- **Undo** takes back what a command did to photos and leaves its entry, marked. The photo then shows its last edit
  that was not undone, so an edit made since stays. Photos in the trash are undone too, so they come back as they were;
  photos the user no longer sees are left out, and nothing tells them from deleted ones.
- Steps are kept as what differs from the one before, some 90 bytes each, and an edit takes some 400 bytes besides.
- Members of the library see it, guests of an album link never. It is not synced: `GET /api/assets/{id}/edits` answers
  when it is asked for.
- When duplicates are merged, the kept photo keeps its history, and an edit it takes over becomes an entry. The history
  goes when the photo is deleted for good.

### Versions

- **A version is a name on an entry of the history:** "Square for Grandma", "Black and white". The photo stays one photo,
  which shows one state everywhere, and to show another is an ordinary edit with its settings, so it can be undone like
  any other. To give a name or take it away draws nothing and changes nothing of what is shown.
- **A state has one name, and a name one state.** A name given anew goes to the state it is given to; the one that had
  it stays in the history, as one does whose name is taken away. The original is always there and needs none. A photo has
  at most 20 versions, a name 1 to 80 characters without line breaks and the like.
- **Two states are the same** if they show the same with the same style, however they are written: compared are the
  settings in one form, without what changes nothing, so that an edit of an older app is found again.
- **Saving as a new version** (`keep` in `setPhotoEdit`) gives the new state its name and, if it has none, the state
  before it too, so that both stay within reach. That second name (`earlier`) is chosen by the app and never taken from
  another version: if it is no longer free, the state stays in the history without one. A name that cannot be kept does
  not cost the edit. The server saves it in the same step and says why in the result (`versionRefused`).
- **The commands** are `keepPhotoVersion`, for any state in the history, `renamePhotoVersion` and `dropPhotoVersion`.
  They are refused for a photo in the trash, as edits are. In the shared library every member may name, rename and drop,
  as every member may edit. Undoing an edit also takes back the names it gave.
- **Who sees them:** the members of the library, in the sync (`versions` of an asset, left out when there are none) and
  in the history. Links and shared albums are told neither the names nor that there are any, and give no version but the
  one that shows, also as a download. Search does not know them.
- **They go along** with the history: into another library, into the sidecar of an export and into snapshots. Going back
  to a snapshot brings back its names, and a photo counts as changed when only those differ.
- **In the web app** "View" in the menu of an edited photo opens them as a strip below it (Shift+V), each drawn from the
  preview. One that is tapped or reached with the arrows shows in the viewer alone, and "Show this one" makes it the one
  shown everywhere. A right click or long press renames it or lets go of it, a plus keeps what is shown now. The ⋮ of
  the editor saves as a new version, and the history marks what is one and makes one of any other state.
- **On Android** "Versions" behind the ⋮ of an edited photo opens the same strip in the place of the bar. Holding a tile
  offers what the right click does. All of it works without a network, for each choice and each name waits for the
  server like an edit; undoing a save takes its names back on the phone at once, as the server does. A name the server
  refuses is told, and the edit stays. The phone compares states with the server's own code (`crates/protocol`). A
  version with settings only a newer app knows is there by its name, to be renamed or let go of, but not to be chosen.
- **On the desktop** the strip opens from the menu of the viewer or with Shift+V, and everything works as in the web app,
  without a network as well, as on Android. See [Editing](desktop.md#editing) on the desktop.
- **An app that does not know them** goes on as before: it skips the field, and its edits leave the versions as they are.
  A server keeps them from `editing` 9 on.

## Import from Immich

- Uses the Immich client from the desktop app (`crates/immich`) with a read-only account, so its
  guard makes changes to Immich impossible.
- Copies originals (Live Photo videos included), favourites, archive state, descriptions and albums,
  and records the Immich id of each asset. A rerun only fetches what is new or changed, so the
  import can run every day while both servers are in use.
- Everything lands in the personal library of the user whose Immich account it came from. What goes
  into the shared library is decided afterwards, by the contribution rules or by hand.
- Faces and search vectors are not imported; they are recomputed.
- An admin sets up the sources: one Immich account per Elea user, with an API key that only needs
  to read. The server checks address and key against Immich before it saves them, stores the key
  encrypted and never returns it. A key may be replaced only by one of the same Immich account.
  Deleting a source keeps what it imported. The import page of administration shows each source's last run
  with its counts and last error, and starts a run on request and follows it until it ends.
- A run lists every asset of the account, since Immich does not mark an asset as changed when only
  its description changes. It takes the account's own assets on the timeline or in the archive;
  locked assets and those of partners stay out, Live Photo videos come with their photo. It fetches
  an original only when its checksum differs from the last run's, so an asset deleted in Elea is not
  imported again while its file stays the same.
- Favourite, archive, description and stars follow Immich only while the Elea asset still has the value
  the import last set, or already has Immich's; a change made in Elea is never overwritten. Stars from
  the file give way to Immich's. For a RAW and a JPEG that became one asset, it is a favourite if either
  is, archived if both are, and takes the first description and the most stars. Tags stay out: Immich
  tells them only one photo at a time, and those from the files are read anyway.
- The albums the account owns become albums of the user; albums others share with it stay out.
  The import only adds to an album, each asset once, so one the user took out stays out. Its name
  follows Immich by the same rule as the fields, and an album the user deleted is not made again.
  An Immich album whose name Elea does not take (empty, over 100 characters) waits until it has one.
- An asset or album that fails is recorded and tried again in the next run; the run goes on. Admins
  see the last run's counts and error and can start a run; one source never runs twice at once.

## Import from Google Photos and folders

- For who leaves Google Photos: the archives Google Takeout delivers, all parts together or one after the other, with
  photos, videos, albums, dates, places, captions, favourites and archive. The same way in takes any folder and ZIP or
  TGZ archives of folders, such as old disks and iCloud exports. Everyone imports for themselves, one import at a time.
- **Two sources.** The web app uploads archives as they are, or the files of a folder. Or the server reads a folder
  below `ELEA_IMPORT_DIR`, which the operator mounts, and only reads it. That folder may hold anybody's photos, so
  admins pick from it, and everyone once an admin allows it.
- **Staging on the server** rather than reading archives in the browser: one parser in Rust for both sources, a
  resumable upload, and everything after it goes on with the tab closed. It costs disk space for a while, up to that
  of the export; each archive is removed as soon as everything in it is through.
- **Nothing changes before the user agrees.** The server first looks through everything and shows what it found:
  photos, videos and albums, what is in Elea already, was deleted before, has no date, is from others, archived, in
  Google's trash, unreadable, and which parts are missing. The user decides on albums, archived photos, those of
  others and, in the shared library, where new photos go; without a choice the contribution rules decide.
- **The file wins over Google** about time and place where it is sound. Google's data fills what is missing, as
  corrections in the database; the file stays as it is. Google gives a moment in UTC, so its local time is that of the
  position, or of the server without one. Where the days differ, the report says so.
- **What is there gains, never loses.** Files are found by the matching of every upload. A photo Elea has already joins
  its album and takes a caption, a favourite, a time or a place only where it has none. What an import filled once it
  does not fill again, so what the user cleared or took out of an album stays that way, however often it runs. A file
  the user deleted for good stays out, as with Immich, and the report names it.
- **An `.xmp` file goes with one photo or none**, always of its own folder. `IMG_1.CR2.xmp` names its photo. `IMG_1.xmp`
  is that of the file whose extension it states, else of the only RAW, photo or video of the name, in this order. Where
  several could be meant it stays out, and the report says so. It only changes the photo in the library that new photos
  go to; when the contribution rules choose and the photo is not there, the one in the other library. The report counts
  the photos from before that changed.
- **Albums:** a Takeout's albums have the title from their metadata; two of the same title stay two. The folders of
  other sources become albums only on request. A photo in a year's folder and in albums is one asset. A folder that an
  earlier import made an album of goes into that album again. When others see it by now, as members or through a link,
  the preview names it before the import starts, since they see the new photos at once.
- **Parts of a Takeout on different days** make what they make together, in any order. What an import found is kept as
  long as it can be looked up, 90 days, and the next one reads it as well: a photo gets the description that came before
  it, and one from before gets the description and the album that come now, by the same rules as a photo that was there
  already. They belong together by the moment in the names of the archives, `takeout-20260101T120000Z-…`; without it
  nothing says that `IMG_1.jpg` is not that of another account. An edited version or the video of a Live Photo that came
  in before its photo stays a photo or video of its own. An album the user deleted is not made again by a later part.
- **Left out:** Google's trash and locked folder, names of people, comments, and whatever is neither photo nor video.
  The report lists every file that did not come in with the reason, on the page and as a CSV file.
- **Taking an import back** moves what it brought to the trash and deletes the albums it made, unless something else
  is in them. Photos that were there before stay, with what they gained, and so does one a phone or Immich has as well,
  since those rely on it. The next import brings back what was taken back.
- An import left alone for 14 days ends and its files go. A finished one can be looked up and taken back for 90 days.
- **Every day by itself**, once an admin turns it on and picks a folder below `ELEA_IMPORT_DIR`, such as the one icloudpd
  fills. New photos become that admin's. This import starts without a preview, so it only adds: photos in Elea stay as
  they are, no album is made, and what was deleted, trashed or taken back stays out. What it dealt with it passes over
  until size or time of the file change, and a file that changed in the last ten minutes waits for the next day. A
  folder with Google's descriptions is read, and waits, as a whole, since what belongs together there is told by all its
  names. A photo that came in before its description stays without, unless somebody imports the part with that by hand.
  Nothing remains of a day without news; the others are listed among the user's imports and can be taken back.
- **A file that is still being loaded** (`.part`, `.crdownload` and the like) is no photo in any import, although its
  bytes begin like one.

## Accounts and access

- There is no open registration. The admin creates an invitation link; the invited person sets up
  their own sign-in with it.
- Sign-in with a password (Argon2id), a passkey or an OIDC provider (Authentik, Authelia, Keycloak,
  Pocket ID). Web sessions use `HttpOnly` cookies.
- **Passkeys** are a second way into the web app; the password stays. A user registers up to 10 on the
  account page after confirming it is them, and names, renames and deletes them. Signing in with one
  needs no username.
- **OIDC providers** are set up by the admin (name, issuer URL, client id and secret) and turned on or
  off. A person connects their account at a provider on the account page, or accepts an invitation
  with one, still choosing username and display name; such an account has no password until its
  user sets one. An identity is the issuer and subject, one per provider and user: no account is
  created on first sign-in and nothing is matched by email. Disconnecting a provider, deleting a
  passkey or deleting a provider is refused when an account would be left with no password, passkey
  or identity at an enabled provider.
- **Hidden photos** need a confirmation too, for that purpose alone: it does not let anybody add a way to sign in, nor
  does the other open the area.
- **Adding a way to sign in** (a passkey, a first password, a connected provider) needs the session
  to be confirmed within the last five minutes: with the password, one of the account's passkeys, or
  by signing in again at a provider the account is connected to. A stolen session alone cannot add one.
- Each phone or desktop install gets its own **device token** at sign-in, stored in the Keychain,
  Keystore or Secret Service and revocable from any client. Tokens are stored hashed.
- **Apps sign in through the browser** (OAuth for native apps, RFC 8252): the app opens a page of the
  web app, the person signs in there with any of their ways, confirms it is them and allows the
  named app, and the browser hands a one-time code back to the app, which exchanges it with its
  PKCE verifier for a device token. Apps can still sign in with the password directly.
- Every request body is parsed into typed structs and rejected when malformed; uploads have a size
  limit and are streamed, never buffered.
- TLS is terminated in front of the server (Tailscale or a reverse proxy); the server itself
  listens on localhost by default.

## Running

- One Docker image for `linux/amd64` and `linux/arm64` with libvips and ffmpeg inside, two volumes
  (originals with the database, derived files) and a single configuration file or environment.
- 4 GB of memory is the floor: images are processed in streaming mode, jobs run with a concurrency
  that follows the available memory, and ML models are chosen to fit next to everything else.
- A Raspberry Pi 5 has no hardware video encoder. Light versions are made on the CPU, one after the other and behind
  all other work, and only of videos that are not light.
- Confining the media tools (see [Confined tools](#implementation)) takes Linux 6.2 or later with Landlock. The kernel
  of Raspberry Pi OS is built without it.
- ML runs on the CPU through ONNX Runtime everywhere. Acceleration (CUDA, OpenVINO) is an optional
  image variant; inside Docker on a Mac the Apple GPU is not reachable.

## Clients

- **Desktop:** the Qt app (`apps/linux`) and its local library (`crates/library`) moved over and have the
  server as a second backend next to Immich, signed in with a device token. Store, media cache and timeline stay
  as they are; how the app syncs, sends commands and shows both libraries, its design and the performance targets
  are in [Desktop app](desktop.md).
- **iOS:** a native SwiftUI app, a full gallery for local and server photos, with a backup of its own (see
  [Backup on iOS](#backup-on-ios)).
  - It is being built, in `apps/ios`: signing in, the timeline, the view of single photos and videos, albums, people, the
    search, the backup, the settings and the [editor](#editing-on-ios) are there. It needs iOS 26.
  - It runs on the same local library as the desktop app, `crates/library`, which reaches Swift through `crates/ios`.
    Its folders are left out of backups, since the server has all of it.
  - Signing in works as on the other devices, with the password or in the browser. The browser is the system's sheet
    within the app and closes once the library, which waits on an address of the device, heard the answer.
  - The device token is in the keychain, for this device only and readable from the first unlock after a start on, as
    a backup with the screen off needs it.
  - **Search:** the server finds photos by a text, 100 at first and then 500 more at a time, before the end is reached;
    filters alone are answered here, offline as well. What was found and is not here yet is counted and sent for. The
    last 20 texts stay on the device until somebody signs out or another person signs in.
  - **Editing** is the editor of `crates/editing`, drawn with Metal from its numbers; tests hold that against the core. An
    edit that would not be drawn exactly does not open: one from a later version, and one whose look, map of a subject or
    light of a RAW is not here and cannot be fetched. Such a photo shows as the server has it, and can go back to its
    original.
  - **People:** who is who is said, kept and undone as on the desktop, offline as well (see [Desktop app](desktop.md)).
    Only the server knows its suggestions and which frames users drew, so offline neither are its suggestions there, nor
    does the app offer to move a frame it has not heard of as drawn since it was opened.
  - iOS asks before an app may reach the local network and otherwise lets requests fail as if there were none. The app
    finds out and says so.
- **Android:** a native Kotlin and Compose app, also a full gallery, in `apps/android`; `core` is its API client and
  session, without Android, `engine` has Rust compute, `media` reads the media store of the phone, `store` holds the
  library, with the files of the phone in it (see [Photos on the phone](#photos-on-the-phone)) and the people (see
  [People on Android](#people-on-android)), and `backup` is the backup (see [Backup on Android](#backup-on-android)).
  - Signing in works as on the desktop, with the password or in the browser with an address of the device itself, so
    it needs no link that belongs to a domain. The browser opens within the app's own task, from where the app may
    bring itself back to the front. A short foreground service keeps the app from being frozen meanwhile; should its
    process end all the same, the next one goes on waiting on the same port.
  - The device token is encrypted with a key of the Android Keystore and left out of backups. Signing out needs the
    server, which revokes the token. A device the server signed out keeps its data until the same person signs in
    again, another one does or the account is removed.
  - Plain HTTP is allowed for hosts on the local network only. Android's network configuration cannot say that, so the
    address is checked in the app, which follows no redirects. Over HTTPS the app also trusts the certificate
    authorities the user has installed on the device, since a server at home may have a certificate of its own. From
    Android 17 on, the app asks for access to the local network when the server is there.
  - Photos, albums, search and library are tabs in a bar that floats over the content; everything else opens as a page
    above them.
  - A long press opens what can be done with an album, a person or a memory, in the order of the web app. On a photo it
    picks that, and dragging on picks more, as in other galleries; a finger lifted from the first one also opens its
    menu, beside which the next tap picks another photo and closes it.
- **Web:** React with shadcn/ui and Base UI, served by the server as static files. Administration is a view of its
  own: its sidebar, grouped into people and data, replaces the library's while an admin is in it, and a link at its
  top or Escape leads back.
  - **The sidebar** leads to the pages of the library and to the albums. In the account every page but the photos can be
    taken out of it, for the user in every browser; what a page holds stays, and so does its address.
  - Small marks tell which albums fill themselves and which are shared. A click on them opens the criteria or who shares
    the album.

API types are defined once in Rust; clients in other languages get them from a generated OpenAPI
document.

### Backup on Android

The user turns the backup on and picks its folders, the camera's to begin with. New photos go up before what was on
the phone earlier, over Wi-Fi unless mobile data is allowed for photos or videos.

**What Android allows.** An upload probe on a Samsung S25+ with Android 17 waited hours for new photos: after 1.5 h
without use the app was in the RARE standby bucket, where a job that wakes for new media runs three times a day off
the charger, and the probe's 15-minute job used those up. From the documentation, the sources of Android 14 to 17 and
tests on Android 16:

- A user-initiated data transfer job can only be scheduled while the app is on the screen, whatever its battery
  setting. Once scheduled it waits for its network and runs for hours, without the quota of other jobs.
- A foreground service can start from the background only when the user has set the app's battery usage to
  "Unrestricted". By then it is not needed: such an app keeps a generous job quota in any bucket and in Doze.
- Without that setting there is no way to be prompt. New photos wait for the charger or for the app to be opened.

So the app asks for unrestricted battery use, with an explanation, and works without it, only later. It has three
jobs: one waits for new media, one for the conditions under which the files left may go, and one looks every six hours
while charging in case something was missed. A backlog that is found while the app is open goes up as a user-initiated
transfer with a notification, from Android 14 on; before that in ordinary jobs, ten minutes at a time.

A process that dies while the job for new media runs leaves that job with Android, ready and never started again.
Every run therefore asks for its continuation first, and a new process asks for the job anew.

**What counts as backed up.** A file is hashed, checked against the server and sent with its last bytes held back
until the bytes read match the hash, so one that changes meanwhile never arrives whole. Without access to the location
Android hands out files without their position; nothing goes up then until the user accepts that, and those files are
sent again once access is given. The backup changes nothing on the phone, and deleting a photo there deletes nothing
on the server. What the user has removed from the phone to [free up space](#freeing-up-space) is to the backup a file
that is gone; if it comes back, its hash keeps it from being sent again.

**What is left out.** A file the user deleted for good on the server is not sent again by itself. It is listed with
those the server refused, says why, and goes up when the user retries it there, or has all of them backed up again on
the account page. Each run reports at its start and end how much is waiting, refused and left out, also when nothing is
new, so the server notices a phone that falls silent.

**Local ids.** The id the server knows an item by is a random one from the app's own record. Android's ids start over
when the media store is rebuilt and could then name another photo. The record follows an item through edits, renames
and moves, and after a rebuild finds it again by folder, name, size and time. A new sign-in is a new device and starts
a new record of what the server has; the hashes keep it from sending anything twice.

**Whose record.** The record and the settings of the backup belong to the user who is signed in. They stay while the
server has signed the device out, and are deleted when the user signs out or someone else signs in.

### Backup on iOS

The user lets the app see their photos and turns the backup on, once they agreed to how many photos and videos go to
which server and account. An account that signs in later begins with the backup off. It takes the whole photo library of
the phone, without what others share in albums and without hidden photos; screenshots can be left out. The record of what
is backed up, the pauses and what the server is asked are in `crates/library`; the app has what only iOS can do.

**How files get up.**

- While the app is open, new photos go up at once. Files are handed to iOS in advance, up to 60 or 512 MB, so they go
  on after the person leaves the app or iOS ends it; an upload that broke off goes on where it was.
- Closed, the app is woken when these uploads are done, now and then for a moment, and for longer while the phone
  charges. iOS decides when, by how much the app is used. If the person swipes the app away, iOS stops the uploads and
  wakes it no more until it is opened again.
- For photos taken while the app is closed there is the background upload extension of PhotoKit, which iOS runs without
  the app. On one iPhone the upload probe got each new Live Photo up 45–72 s after capture, overnight and with the app
  never opened. On another, with iOS 27, it ran only once the phone was put on the charger. So it comes on top and does
  not replace the rest.

**The extension** (`apps/ios/Uploads`) needs iOS 27, before which it could not be kept off mobile data, and access to
all photos. The app gives it an errand with the address of the server, the token and the settings, in the keychain, and
takes that back when the backup is turned off, waits for the charger or the account goes. It takes only what came into
the photo library since; edits, more than 200 new photos at once and originals that are only in iCloud it leaves to the
app. It asks the server what is there already and so sends nothing the app has sent. The app asks in turn, and learns
the hashes of what the extension sent instead of reading those files. The simulator cannot turn the extension on.

**What it may cost.**

- Nothing is looked for by the clock. PhotoKit tells what changed since the last time, and each file is read once, which
  copies and hashes it.
- Mobile data is off until the user allows it for photos or for videos. A network set to save data is left alone.
- In Low Power Mode and below 20 % battery nothing new is sent unless the phone charges, and when it is hot nothing at all.
- More than 200 new photos at once go up only while the phone charges or the app is open. Originals that are only in
  iCloud are fetched only while it charges, without mobile data.
- After trouble the pauses get longer: up to an hour for the server, up to six for a single photo.

What is left out and whose record it is are as on Android. Of a photo edited on the phone the edit goes up as well,
beside its original. The local id is PhotoKit's.

### Photos on the phone

The Android app shows what is only on the phone among the photos of the server, with a small sign for "not backed up
yet", so a photo is there as soon as it is taken, offline too and with the backup off.

- **Which folders:** those the backup takes, the camera's to begin with, also while it is off. What the timeline shows
  is then what is or would be backed up, and the pictures of chats stay out of it.
- **One entry per picture:** a file whose SHA-256 the server has, in any resource of any asset the user can see,
  archive and trash included, is that asset. Every other one is an entry of its own. Only files as long as a resource
  of the server or as another file need to be read for that. One that may be on the server is left out until it has
  been. Copies on the phone are one entry, and so is a photo with its RAW or video of the same name. The photos of a
  burst are entries of their own until the server has stacked them, since the app does not read burst ids. A file of a
  photo the user hides is no entry either, see [Hidden photos on Android](#hidden-photos-on-android).
- **Nothing moves when it is backed up:** the capture time is read from the file by the rules of the server, and the
  asset takes over the key of the file, so selection, viewer and scroll position stay with the picture. A video with a
  position is placed in the time zone of the phone, since the app has no map of time zones.
- **What can be done:** sharing, and deleting where the file is, which goes through Android's own question and trash
  and says that it is the only copy. Everything else needs the server and is not offered until it has the photo; the
  bar says so. Android 10 offers no deletion: it forgets the file but leaves it in place.
- **Pictures** come from the phone, also for assets of the server that are there unchanged. Without access to
  locations Android hands out files without their position, so a photo another device uploaded whole shows twice until
  that access is given.
- **Motion** plays from the phone as well, offline too: the clip inside a motion photo, which the app finds by the
  rules of the server, or the video next to the photo.

### Freeing up space

The one place where the app removes files from the phone because the server has them. It starts only from the page of
the backup, never by itself, and nothing but Android's own question to the user deletes anything.

- **What is offered:** photos and videos whose every file the server has, older than what the user keeps (7, 30 or 90
  days, 30 to begin with, or nothing) and, unless switched off, not a favourite of the phone's gallery. The user looks
  through them and leaves out what should stay. Nothing is offered without access to all photos and their locations,
  since the app could then neither see what belongs together nor read the files as they are. Files in Android's trash,
  not yet complete or on a card that is not in are not offered either.
- **What belongs together** goes together or stays: files of one folder with the same name but for the ending, so RAW,
  JPEG and the clip of a Live Photo. A motion photo is one file.
- **What counts as safe:** the local copy of the library only suggests. Before the question every file is read and
  hashed once more and must be what it was, and right before the question the server confirms each hash
  (`POST /api/uploads/confirm`, see [uploads](uploads.md#before-removing-a-file)): it is an original of a photo the user
  sees, outside the trash, and in the storage in full length. The media store must also list the files as they were
  read, with nothing new next to them. Whatever fails one of these stays, and the user is told how many and why.
  Without the server nothing can be removed.
- **What is left to chance:** Android's question takes no conditions. An app that changes a file while the question is
  on the screen changes one that is then deleted. The confirmation does not hash the original on the server again; the
  regular check of the storage does.
- **Afterwards** the app looks which files are really gone and says so, with the space they took. What was asked is
  written down before the question shows, so this also holds after the app was ended. More than 2,000 files are asked
  about in several questions; refusing one ends it.
- **In the timeline** nothing moves: the entry is the asset of the server before and after, and only loses its file.
- **Android 10** forgets a file without deleting it when an app asks for its removal, so there it is not offered.

### Shared from other apps

Other apps can hand photos and videos to the Android app through Android's share menu. The user says whether they go to
the personal or the shared library and, if they like, to which albums, also a new one.

- **A copy first:** what another app shares can be read only while the page is open. The app therefore copies it at
  once into a directory of its own, and sends nothing before the user has said where it goes. The copy goes when the
  server has the file and it is where it should be, when the user leaves the page or signs out, and at the next start
  of the app if it was never sent. 200 MB stay free on the phone.
- **Nothing is believed:** what a file is, its size and its hash come from its bytes. The name another app gives is
  only shown and sent along; the copy has a random one. Paths and files of the app itself are refused, or another app
  could have it upload what is none of its business.
- **The queue is that of the backup:** the copies are files of its record, with resumed uploads, the conditions of the
  user and the jobs that go on when the app is closed. They are sent with the backup off too, and then alone. After the
  upload the app moves the photo to the shared library if need be and adds it to the albums, and repeats what fails
  until the server has answered.
- **What is there already** is not uploaded again but moved and added to albums as chosen. What is in the trash stays
  there, and the user is told. The local copy of the library decides that, after a sync of three seconds at most; a
  file it does not know is recognised by the server.
- **Places:** Android leaves the position out of photos of its media store unless the app may read it. The page says so
  and asks for that access. What other apps strip themselves is gone.

### App lock on Android

Whoever wants to can lock the Android app, in its settings. It then opens with a fingerprint or a face, as the phone
offers it, or with the phone's screen lock. It is off at first and belongs to the phone, not to the account.

It is a lock against somebody who holds the unlocked phone, **not encryption**: the photos on the phone lie where they
lay before, in the store of the app and in the phone's own gallery, and whoever knows the PIN of the phone opens the
app too.

- **When it locks:** at every start, also after Android ended the app, and once the app was away for a minute, or as
  chosen at once, for 5 or for 15 minutes. A minute is enough to share a photo or to copy a code, and too short for a
  phone left on a table. Away means that no page of the app is on the screen. Turning the phone, a permission, the share
  sheet or Android's question before deleting are not; another app is, and so is the browser while signing in. The time
  is that since the phone started, which nobody can set.
- **While it is locked** the pages are not there at all, rather than covered: nothing is behind the question, for
  TalkBack or in the overview of recent apps. What was asked for meanwhile, a memory or a photo of the widget or what
  another app shares, opens afterwards, and an edit goes on where it was. Backup, sync and waiting changes go on.
- **Turning it on and off** needs the finger as well. Signing in opens the app, since it shows who somebody is.
- **Without a screen lock** on the phone it cannot be turned on. When the screen lock is taken away later, which needs
  its PIN, the app says that its lock no longer holds and opens with a button: nobody loses their photos by it, and
  nothing looks locked that is not. With a new screen lock it holds again.
- **Outside the app:** the notification of memories shows no photo, year or number while the lock is on. The widget goes
  on showing photos, since somebody put it there on purpose; the settings say so.
- **Before Android 13** an app can only keep its picture out of the overview by forbidding screenshots, so there are
  none of the app while the lock is on. Later versions tell the two apart.

### Hidden photos on Android

- **Hiding** is in the menus and takes effect at once, offline too: what goes along by the rules of the server and is
  known to the app goes with it, and the pictures the app keeps of it are deleted, or with the next start when it ended
  before that. A photo the server does not have yet cannot be hidden.
- **The gallery of the phone** still shows the file, which the app says. Once the server confirms that it keeps the file,
  the app offers to delete it there, as when [freeing up space](#freeing-up-space): the file is read again, the server is
  asked again, and Android asks the user. Android 10 offers no such deletion.
- **A file that stays on the phone** must not turn up as "only on the phone". When a photo is gone from the library while
  its file is still there, the app asks the server whether it has the file, and leaves it out if so. It asks about files
  the server had and those of the backup, never about others: a newly installed app with the backup off shows such a
  file, as the gallery does. The app says so where it offers to delete the file.
- **The area** opens with the password of the account. With it the user can have the fingerprint open it from then on:
  the server makes a key for the device, encrypted with a key of the Android Keystore that only a strong fingerprint or
  face unlocks, for each use anew and never the PIN. A new finger on the phone voids it, signing out deletes it, and the
  password remains. It closes when the user leaves the page or the app.
- **Nothing stays on the phone:** its pictures and videos are in memory alone, and screenshots and the overview of recent
  apps show nothing of it. Sharing and originals are left to the web app.
- **The notification of memories** goes when the user hides the photo on it. The widget draws from the store and leaves
  it out by itself.

### Menus and shortcuts of the web app

- **One definition** says what can be done with photos, in which order and with which key. The menu of a tile, that of
  the photo in the viewer, the "…" of the viewer and of the selection bar and the buttons beside them are all made from
  it. What makes no sense for the photos is left out; what the user may not do says why.
- **Groups:** open; favourite and album; edit and correct; ways to look at it; archive, hiding, library and download;
  trash, last and apart. What is needed less often lies one level down. Only what is used all the time is a button as
  well: in the viewer favourite, edit, album, trash and info, and the text of a photo that has some.
- **The same by every way:** a right click, a long press, the menu key or Shift+F10 and "…" open the same entries.
  Nothing is behind a right click or a key alone. In fields and over selected text the menu of the browser stays.
- **Where there is a menu:** albums, in their list, in the sidebar and on their page, and the heading over them there;
  people, on their cards, on their page, in the info and by the names on a photo; the photos of a stack; suggested
  duplicates and each photo of them; links; uploads; and in the settings users, sign-in providers, passkeys, Immich
  accounts and presets. In the sidebar Photos takes uploads, Albums makes a new one and Trash is emptied. Places and
  memories only open, so their links keep the menu of the browser with its new tab.
- **Emptying the trash** counts first and says how much goes for good. What others added to the shared library stays, and
  so does what arrives in the trash while the question is open.
- **The same keys everywhere:** they act on the photo in the viewer, on a selection and, without one, on the focused
  tile. `?` lists those of the place one is in. A key that can turn, copy or paste nothing says why.
- **Stars** come with 1 to 5 and go with 0, with undo as after the dialog. The digit a photo has already leaves it as it
  is. In an album photos may not be the user's to change; there, as in the trash and in the hidden area, the keys say so.
- **Z** goes in close and back, as a double click does. 0 fits the photo only where no stars are given: in the editor,
  for photos from guests and in the comparison of duplicates.
- **Select all** (Ctrl or Cmd+A, or the button in the bar of a selection) means every photo of the grid. What is not
  loaded yet is loaded first, and only then, all at once, is anything picked: when something cannot be loaded nothing is,
  so an action never touches less than the bar says. Escape stops the loading and clears the selection. In fields,
  dialogs and over marked text the key stays the browser's.
- **Light and colour** are copied with C and pasted with V, or with Ctrl or Cmd as text is, which keeps its keys while
  some is selected. The editor copies what it shows and pastes as one step. What was copied stays in the storage of the
  browser, for all tabs, until the user signs out. Turn and crop belong to one photo and are never copied.
- **A video** has its speed on a button, from half to double, which goes with the video and is not kept. Shift and the
  arrows, or a double tap at its left or right, jump 10 seconds; J and L are not free, as letters act on every photo.
  Space plays and pauses, `<` and `>` change the speed. The rest is left to the controls of the browser.
  The still stays until the first picture is there. Beside the speeds is the choice of the original quality where the
  light version stands in for an original the browser decodes; it goes on at the same place and holds for that video
  until the viewer closes.
- **The info** goes from what people look for to what they rarely need: caption, people, when, where, then camera and
  size in two lines, the edit, the library and the files, folded up when there are many. No fact is told twice.

### Order

- **Photos** go by when they were taken, or by when they were added; the headings then say so. The favourites, the
  archive, places and people always go by when photos were taken, [collections](#collections) too, except what was
  added or edited last.
- **An album** goes from its oldest photo to its newest, the other way round, or by what was added last, in the grid, the
  viewer and the slideshow. A smart album has no moment of adding, so it takes the arrival in the library. A link shows
  the oldest first.
- **The list of albums** goes by when they were created, by name or by the newest photo, in the sidebar as well.
- Each is a view of one browser, computer or phone, for every album of its own, and changes nothing for others. The
  desktop app and the Android app have the orders of an album; their photos go by when they were taken, the list of
  albums on Android by when they were created and on the desktop by the newest photo.

### Comparing photos

The web app, the desktop app and the [Android app](#comparing-photos-on-android) show 2 to 12 selected photos beside each
other on the whole screen, to choose the best of several similar ones. "Compare" is in the menus of a selection, and K
does the same. Of a stack it takes every photo, as the timeline shows only one of them. Videos are left out, and it says
so; of a Live Photo it shows the photo.

- **As large as possible:** as many in a row as makes the photos largest, whatever their shapes. On a phone two are on
  screen, and a swipe or the arrows below lead to the next two.
- **The same spot in all:** zooming and moving one moves the others. A photo of another shape stops at its own edge. The
  file at full size is loaded once the screen shows more pixels than the preview has.
- **Memory:** in the web app at most 300 million pixels are shown at full size at once, twelve photos of 24 megapixels or
  six of 48; the desktop app goes by the memory of the computer ([desktop.md](desktop.md#comparing-photos)). The photo
  with the focus is always among them; the others stay with the preview and say so.
- **Keys:** the arrows move the focus. X takes the photo out, and the others grow; Shift+X or a click on its small
  picture brings it back. Favourites and stars have the keys of the viewer.
- **Taking a photo out changes nothing in the library.** "Keep these" closes the comparison; if photos were taken out, it
  first asks whether they stay or go to the trash, with their number. That is undone like any other trashing. The photos
  that are kept are not marked in any way.
- **Photos in an album that are not in the user's libraries** can be compared, but only as the album shows them, without
  the full size. They get no stars and never go to the trash; the question at the end says how many stay.
- **Offline** the desktop app compares what is kept on the computer and says so on each photo it has only a small picture
  of. Finding similar ones needs the server, and it says that instead of finding none.
- **Similar ones around a photo:** for a single photo of the user's libraries, K and "Compare with similar ones" in its
  menus, in the viewer under "View", find the others by themselves and start at that photo. They change no selection.
  When there are none, a message says so.
  - From the photo on, a chain goes back and forward through those of the same library and the same contributor, as long
    as the next was taken at most 30 seconds after the one before.
  - Of the chain count those whose perceptual hash differs by at most 20 of 64 bits from that of the photo, and those
    taken at most 3 seconds from it, whatever they look like. The photos of its stack always count. Of more than 12 the
    nearest in time are taken.
  - Videos and what the user does not see in the timeline are left out and do not carry the chain on: trash, hidden
    photos and those from guests that wait. An archived photo is compared with archived ones, any other with the others.
  - The times are the local ones of the cameras. Where the time zone changes in between, photos taken in one go may lie
    an hour apart and are not found, or others an hour apart may seem to be taken together; those still have to look
    alike, unless they are within the 3 seconds. A photo without a time has only its stack.
  - The server looks at no more than 500 photos in each direction, so a timelapse costs no more than a series.
- **What is gone meanwhile**, deleted or trashed elsewhere, leaves the comparison, which says so. The trash, the hidden
  area, photos from guests and links have no comparison.

### Slideshow

The web app, the desktop app and the Android app show the photos and videos of a timeline, an album, a person, a memory
or a search one after the other on the whole screen, in the order of that place; the web app those of an album link as
well. On the web and the desktop, S starts it from the photo in the viewer or in focus, or else from the first one in
view; of several picked ones it shows only those. It is in the menus as well. On Android and the desktop a button at the
top of the page starts it the same way, and on Android the menus.

- A photo stays for 5 seconds unless another time is chosen, which the browser, computer or phone remembers. The next one
  fades in once it is decoded, or simply appears with reduced motion. After the last it starts over where it began.
- A video plays to its end with its sound, or without where the browser asks for a click first. A Live Photo moves once,
  but not with reduced motion. A video that is not ready yet shows its still like a photo. Edited photos show edited.
- What cannot be loaded is passed over; after three in a row it stops and says so. The desktop app goes on with the
  pictures it keeps, small ones as well, and says so only when it has none.
- It keeps the screen on while it plays and waits while its tab or the app is hidden. When it ends, the viewer or the
  grid is at the photo shown last.
- On Android a tap pauses it and goes on, a swipe to the side leads to the next or the previous one, and a swipe down or
  Back ends it. The controls hide after a moment while it plays, but not with TalkBack.

### Names on a photo

The viewers of the web app and the desktop app show who is who on the photo itself. A photo opens without any of it: the
mouse over a face brings up its frame and a tag with the name, which opens the same actions as the list of people in the
info, and pointing at somebody in that list shows where they are. N shows all of them until the viewer closes, as do the
menu on the web and a button on the desktop. A tag goes next to its face, clear of the other faces and tags; in a crowd
the faces without room for one are buttons themselves on the web and show their name when pointed at on the desktop.
Album links show neither names nor frames. Whoever the crop of an edited photo leaves out has no frame, but stays in the
photo for the People pages and in the info, which says so. While the original shows there are no frames, as the faces are
elsewhere in that picture.

The other apps get marked faces through the sync as they are and need no change to show who is in a photo. To offer the
same they need:

- **Frames:** the place of each face is in the sync, in parts of the picture shown, so of an edited photo as edited. A
  face without width or height is cut away and gets no frame.
- **Adding:** `addFace` with an id the app makes, then `createPerson` or `assignFaces` with that id, so it can wait
  offline like other changes. `place_taken` means that somebody marked that person meanwhile: the app takes its frame
  back, with what it said about it, and says so.
- **The picture meant:** both `addFace` and `moveFace` carry the `geometryId` of the rendering the app showed, none when
  it has none or for the photo as its file is. It names turn and crop and stays when only light and colour change.
  `picture_changed` means that the photo was turned or cropped since, also while the app was offline: the place is
  wrong now, so the app takes the frame back and lets the user place it anew.
- **Moving and removing:** `moveFace` and `dismissFace`. Whether a user drew a frame is in the details of an asset
  (`drawn`), not in the sync; an app that offers moving offline needs it there first. A cut-out changes with its frame,
  so an app that keeps cut-outs has to fetch it again once the place changes.
- **Undoing:** `undoPeopleEdit`, as for every change of people.

The apps for Android and iOS do so. A photo opens without names: a button in the viewer shows them until the viewer
closes, along with the bars, and the info can point at a single face. Somebody is added by a tap on their face, and the
frame then fitted by its corners; two fingers move the photo below it. A screen reader puts the frame down, moves and
sizes it with actions instead.

### Text in photos

The web app opens a photo without it. A photo with text has a button for it, W does the same, and it then stays on for
the next photos until the viewer closes. The photo dims but for the lines, whose text is selected right on it, turned,
slanted or zoomed as it may be: with the mouse from character to character, with a finger by holding a word, or all with
Ctrl+A or "Copy all text". What is copied has a line for each row of the photo. Pages, e-mail addresses and phone
numbers are links; a page opens only over `http` or `https`, and a row of digits is a phone number only when it is
written as one. A right click on text opens the menu of the browser, everywhere else that of the photo. After a search
the words found are marked at once. While the original of an edited photo shows, the text is that of the original, with
what a crop cut away; that of a photo edited on a phone shows none, since only the edited file was read. In the results
of a search, a photo found by words says at its foot which and where they are from: the photo, its caption, the name of
its file or its camera. A line above says when only these were searched.

The server reads the text; an app needs none of it in its store, and the sync carries none.

- **Searching:** the answer of the search says for which rows of text a photo was found and where each is from. An app
  shows the first below the photo or in place of its caption, with the found parts set off, and searches its own store
  by names as before.
- **Selecting:** when a photo is opened, the app asks for its text and offers to show it if there are lines. It lays each word
  into its rectangle: the line runs from the first corner to the second and is as high as the way to the fourth; the
  words are parts of its length. The place moves with zoom, and an app that draws an edit the server has not drawn asks
  for the untouched photo and maps the corners itself, as it does with faces.
- **On the phone:** Android and iOS can read text themselves. For photos not backed up yet an app may use that; for the
  others the server's text is the same on every device.

The Android app does so with the server's text alone. A photo with text has a round button for it above the actions,
which shows the same as in the web app and stays on until the viewer closes; it takes the place of the names, since both
would lie on top of each other. Holding a word selects it, the handles move the ends from letter to letter, and the bar
of the system copies, shares or selects all. A tap opens a link or, with something selected, ends that; everything else a
finger does moves the photo as before. A screen reader gets one node for each row. The app asks for the text once a
photo was looked at for a moment and keeps it in memory while the viewer is open, so offline, on an older server and
with the recognition off there is no button and nothing is said. In the results of a search the row stands at the foot
of the tile, and what is around the words found makes room for them. The same button frames the QR codes of a photo. A
tap on one shows what it says, and "Open page" there hands the address to the app the phone opens links with.

So does the desktop app. The button is among those of the viewer, W does the same, and next to it "Copy all text" shows
while the text does. With the mouse it is as in any text: a drag selects from letter to letter, a double click the word,
a triple click the row, and Shift extends the selection; Ctrl+A and Ctrl+C are for the text while it shows, and Esc ends
a selection before it closes the viewer. A click opens a link, and a right click has what else can be done with it. The
button also frames the QR codes of a photo, and a click on one shows what it says.
Beside the letters the photo moves and zooms as before. What the desktop draws itself, an edit still on its way to the
server or the original, has its text where it belongs. In the results of a search the row stands at the foot of tiles
wide enough for a word.

### People on Android

The app keeps the people and faces the sync carries, so who is in a photo and which photos show somebody are there
offline. An app that skipped them before syncs from the start once; until that is through, what it had stays in place
and changes that wait for the server are kept.

- **Offline:** names, hiding, the cover, which face is whose, and adding, moving and removing frames wait for the server
  like other changes, and so does undoing them. So does a new person, whose id the phone makes: what is said about them next can refer to it. What the
  server refuses is taken back and said.
- **Only with the server:** merging two people and saying that they are not the same. The server alone knows who both
  are by now, and a merge it refused later would have to be taken apart along with everything said since. Its
  suggestions are not synced either. The app says so where it matters.
- **Drawn frames:** the sync does not say which frames users drew, so without the server the app offers to move only
  those drawn on this phone.
- **Pictures of faces** are in the app's cache of images, which the server's cut-outs fill, and in no backup of the
  phone. Until the server has heard of a frame, the app cuts the face out of the photo itself. Each goes with its face, all of them when the server deletes the faces of a library or the user signs out.
  Nothing about people is written to the log or a notification.

### Shared and smart albums on Android

Albums somebody shares with the user and albums that fill themselves stand among the others, and say whose they are,
with how many people they are shared, and that they are smart. The app reads them from the server, since the sync does
not bring them, and keeps the list and the albums opened before for offline.

- **What the album alone leads to** shows when it was taken and who added it, never where or with what. It can be saved
  or shared when the server allows it, and taken out by who added it and by the owner; nothing else is offered. A photo
  that is in one of the user's libraries as well is an ordinary one.
- **Up to date:** an open album is read again whenever the server tells of a change. The others follow when they are
  opened, or at once when they were read before.
- **Once sharing ends,** the entries, their thumbhashes and all pictures the app fetched for them are deleted as soon as
  the phone hears of it, also while a picture is still on its way. A phone that is offline hears of it when it reaches
  the server again. What another app was given before that is that app's; the copy the app made for it goes after
  a day.
- **Offline:** adding photos to an album and taking them out wait like other changes; a refusal is taken back and said.
  Sharing, roles, downloads and leaving need the server, so nobody believes an album is private while that waits.
- **Notices** say who shared an album, also to somebody who is in no shared library.
- **Criteria** of a smart album are made and changed as on the web, with what they would show below them, and need the
  server. Saving sends back what the app does not know in them as it came, and names it among the criteria. An album
  whose rule has a newer version than the app knows can only be changed in the browser. The filters of a search begin
  a new album as on the web, which leaves its words behind and says so.
- **Links** are made, listed, changed and revoked with the server alone. The page of an own album says how many there
  are and how many have expired, once the server has answered. Guests can be let add photos.
- **What guests sent** has a page in the library, by batch as on the web, once guests may add photos or something is
  left of theirs. Accepting, declining, putting back and deleting need the server and never wait on the phone: when an
  answer gets lost, the app asks for the list again and shows what the server says. The pictures are kept in memory
  alone, so nothing of a stranger's outlasts the app or a sign-out. Unlike on the web, a video shows as a still with its
  length until it is accepted: the web leaves the guest's file to the browser, which seals it off, while a player on the
  phone would open it with the rights of the app.
- **The cover** is chosen from the menu of a photo, waits offline like other changes and can be left to the server
  again.
- **The order** of an album is the phone's own. By what was added last it goes without months. For albums the sync does
  not bring, only the server knows that order: the app asks for it while the album is open and keeps it for offline.

### Collections on Android

Collections have a page in the library, with the names, groups and rules of the web. The app tells them from its own
store, so they are there offline, and an edit that still waits counts as one.

- **After an update** the app fetches the library once more, since its store does not know yet what belongs to them.
  Until then the page says so, and never that there are none. The photos, what waits for the server and the pictures on
  the phone stay as they are; a fetch that breaks off goes on where it stopped.
- **An older server** does not tell what belongs to them. The page says that, the search and smart albums do not offer
  collections, and the app asks again after each sync.
- **Files only on the phone** belong to none until they are backed up, as they have no place or people either.
- **What was added or edited last** goes by that time, and its months say so.
- **What photos show** the app knows from the sync, so these collections are there and counted offline, too. "Not a
  receipt" and "Recognised as…" wait for the server like other corrections, and each can be undone. How far recognising
  is only the server knows: the page asks while it is open. Without an answer it says of none of them that it is empty.
- **Pinned** things stand above the groups. Holding a tile pins it, moves it forward or back or takes it away; the pages
  of what can be pinned have a button, the menus of albums and people an item. All of it works offline: each step waits
  in the queue on its own and is laid over the list the server last told, so a pin from another device stays. The
  favourites and places have an icon there, everything else its picture. An older server offers no pinning.
- **Trips** stand between what is pinned and the groups: the latest six, and all of them behind the title. The server
  tells only who was on which when; what a trip holds the app finds in its own store, so trips open offline and count
  what the shown library has. Naming and hiding wait in the queue like pins.

### Corrections on Android

The info sheet corrects a photo, the menu of a selection many, in every grid but the trash. The first and last result
are shown before saving, and the message after it offers the undo.

- **Offline:** setting, shifting and removing wait for the server like other changes, since the phone knows what comes
  of them: the timeline with its months, memories, places and the map follow at once. A shift is by a difference, so
  what somebody else corrected meanwhile is shifted too. The undo waits as well and shows the old value until the
  server answers. What the server refuses is taken back and said.
- **Only with the server:** the reset, as only the server knows what the files say. The app says so and leaves the
  question open.
- **Names of places** are the server's. A place found by its name shows that name at once; a pin shows its coordinates
  until the server has named them, and the app says so. The search asks the server; without it only places the library
  already has are found.
- **Only on the phone:** what is not backed up cannot be corrected, and the app says why. A correction that waited for
  the backup would leave the phone showing another time than its file for as long as the backup is off. No file on the
  phone is ever written to, and a copy of a corrected photo on the phone does not bring its old time back.

### Comparing photos on Android

The [rules](#comparing-photos) are those of the web app, in `core` and tested with the cases of
`crates/protocol/comparison-cases.json`. "Compare" is in the menu of picked photos, "Compare with similar ones" in that
of a single photo and in the viewer.

- **Upright on a phone two photos show at a time.** A swipe or the arrows below lead to the next two. From 600 dp of
  width on, and on a phone held sideways, all of them show at once.
- **One finger turns to the next photos** while all of each shows, and moves them once they are enlarged. Two fingers
  enlarge and move all of them together, two taps enlarge what is below them or show all again. A tap chooses the photo
  that favourites and stars are for. A screen reader has actions for all of this.
- **Full size:** once a photo has more pixels on the screen than its preview, only the part that shows is read from its
  file, in no more detail than the screen has, when the fingers rest. The file on the phone comes before that of the
  server. Of a HEIC Android decodes everything to give a part, so these are read one after the other. What it cannot read
  in parts is read whole, in as many pixels as the memory allows.
- **Memory** goes by all that the phone has. The previews together take at most a sixteenth of it and never more than
  192 MB, what is read of the files a sixty-fourth and never more than 128 MB, 32 MB for one photo. It is let go of when
  Android wants memory back.
- **What is only on the phone** is compared like the others. It gets no favourites and stars before it is backed up, and
  the app says so. It is never part of the question at the end, which says how many stay: deleting from the phone is for
  good or goes to the trash of the phone, so it stays a step of its own.
- **Moving to the trash** is followed by a message with "Undo", which brings all of them back.
- **Without the server** the photos are compared as far as they are on the phone, and each that has only a small picture
  says so. Similar ones cannot be looked for then, which the app says, as it does when the server is too old.
- **Back** closes the comparison and changes nothing; what was picked stays picked. Turning the phone or coming back
  after Android ended the app leads on where one was.

### Editing on Android

A photo opens in the editor from the viewer; a selection is turned and gets a look from its menu. The crop stays in the
middle while one finger moves the photo below it and two enlarge it, its sides and corners are dragged, and a ruler
straightens. An icon beside the angle opens the two sliders of the [perspective](#perspective), if the server is new
enough to draw one. While the crop, the ruler or one of these sliders moves, a grid lies over the photo. Under a finger
the ruler and the sliders tick at even marks, and stronger where they change nothing and at their ends. So does a free
crop that meets one of the usual ratios, and a point of a curve that is set, removed or stopped. A screen reader finds
each side of the crop as a slider and moves the crop with actions. A floating bar leads to looks, crop, light and
colour; the editor begins with the looks. Light and colour have a slider for each setting: one at a time below the
photo, which is what one looks at, and all of them beside it on a phone held sideways. Two taps on a slider or one on
its number set it back. The tone curve, the colour ranges and the grading come after the sliders. A finger drags a point
of the curve or, where nothing has to scroll, the curve itself; a tap sets a point and a second one takes it away.

- **The photo is a slider:** one finger that goes sideways over it changes the chosen setting, or the strength of a
  look, from the value it has. The width of the photo leads from one end to the other. Further than 48 dp up or down
  from where it began the finger changes it in finer steps, half as much at 112 dp and an eighth at the least. One
  swipe is one step of the history. A finger that lies still for 250 ms has the photo show without light and colour; one
  that moves 2 dp meanwhile does not lie still, so the photo does not flash as a swipe begins. The curve, the colour
  ranges and the grading have no single setting that is chosen, so a swipe does nothing there. A swipe from the edge of
  the screen is Android's. The sliders stay, for screen readers and for whoever likes them better.
- **Two fingers move and zoom the photo**, one never does, in every part but the crop, which has gestures of its own. A
  second finger within 300 ms takes back what the first one changed, without a step of the history and without a tick.
  Two taps show a pixel of the photo as one of the screen, and two more all of it.
- **Full screen** leaves nothing on the photo and hides the bars of the system. A photo that is wider than high turns
  the phone's screen, also where that is locked, with the parts at the left and a list of settings with their values
  at the right; the photo gets the full height. An upright one keeps one row of controls below it. Everything of the
  editor is there: the curve, looks, the crop and the history take a wider column, to which the photo glides. While a
  finger swipes, all but the photo, the name, the value and a scale fades. The same icon, the back gesture or turning
  the phone back leads out. The orientation is given back on each of these ways, and at the next start if Android ended
  the app meanwhile. A line says once that the photo can be swiped, until somebody has.
- **[Masks](#masks)** lie on the photo with handles for one finger, which takes the closest one within 28 dp or the line
  of a shape within 20 dp; anywhere else it swipes the chosen setting of the mask. While the brush is on, one finger
  paints instead. Two still move and zoom, and a second one within 300 ms takes back the shape or the stroke. The area
  shows in red while a shape, a stroke or what narrows it changes, and on demand. A screen reader finds each handle
  and moves it with actions. A mask of several shapes has a row of them above that of the masks, whose icons say whether
  each adds, takes away or leaves the mask only within it. Where height is short, one row has either: the shapes of the
  chosen mask, beside a chip back to the masks. The other shapes are thin lines on the photo.
- **The subject and the background** come from the plus of the masks as [in the web app](#masks), with the same rules for
  what is looked for. A row above the masks shows that, with a button that gives it up. The search outlasts a turn of the
  screen and ends with the editor. Android cuts off an app that nobody sees: if the connection breaks meanwhile, the app
  asks once more when the user comes back, and the server does not begin anew what it is at. The map comes before the
  mask is added and stays on the phone as long as an edit, a waiting change or a version names it, so such a photo is
  drawn offline as well. Without the map the phone never draws the photo without the mask: the grid and the viewer keep
  the server's picture, and the editor shows the photo without light and colour and says why. A mask that changes
  nothing yet takes nothing from the photo: there the editor says that its area cannot be shown.
- **The sky and everything but that** are two further entries of that plus, with the rules of [the web app](#masks) for
  when they are there, what they are not possible with and what is told of them. An edit with two maps waits for both,
  is drawn with both and keeps both on the phone. The shader has the edges of the two subjects below each other in one
  texture, and works out the second one only where a photo has it.
- **One person and everything but one** are two more, with the letters, the cut-outs and the rules of [the web
  app](#masks). The choice takes the place of the controls, for which there is no room beside it. While it is open a tap
  on the photo is for it alone and a swipe turns nothing. The phone has the maps of all persons before it lets one be
  chosen, so the mask shows at once. Back, undo and leaving the masks end the choice and nothing else, and turning the
  phone keeps it. A screen reader chooses from the cut-outs, whose names say the letter and whether somebody is on the
  left, in the middle or on the right.
- **The sky, persons and the subject are improved** from the page of the looks, by the same recipes, names and rules as
  in the [web app](#masks). Chips choose between them and the whole photo, which stays where it is meanwhile. Tiles show
  what each makes of the photo, a second tap on one takes it away, and a swipe over the photo changes its strength.
  Above the tiles are the cut-outs of persons, and the icon beside them leads to the masks. Held sideways, a phone has
  the strength further down, or under the finger on the photo.
  - **The search goes on only while the app is seen.** What was found is known until the editor closes, after a turn of
    the phone too. What a photo has can be changed offline, as its map is on the phone.
  - **Of persons only the maps of those chosen are loaded**, and with them what the phone works out of the photo for
    each, some megabytes. It keeps that for the last six, as many as are ever drawn at once, and works it out anew for
    others.
- **[Retouching](#retouching)** takes all that one finger does on the photo. It takes hold of what is closest within
  20 dp: the source of the chosen spot, the spot or the dot of another. What it covers shows in a loupe above it, at the
  top of the photo beside it, with no other mark than a line around the brush, the spot or the source it drags. A screen
  reader finds each spot, chooses and deletes it, and moves the source of the chosen one with actions. A drag draws only
  what changed, on the preview and on what was read of the file. The ring around a corrected [eye](#red-eyes) is
  dragged, found by a screen reader and deleted the same way.
- **The tabs** stand close together on a narrow phone, and without the name of the open one where it has no room; none is
  smaller than 48 dp. Below 360 dp they scroll, with the open one always in sight.
- **Enlarged, the photo is sharp:** the editor works on the preview with 2048 pixels, about 11 MB. Once the screen would
  show more, the part in sight and half as much again around it is read from the file on the phone or the server's
  original, in no more pixels than the screen needs and at most 32 MB or a 256th of the phone's memory. Tables and maps
  for light, clarity and texture stay those of the preview, so nothing but the sharpness changes. The part goes when all
  of the photo has shown for ten seconds, or when Android wants the memory. Before Android 13, and for files Android
  reads only as a whole, it is all of the photo within the same limit. Of a RAW it is what the server makes of it in full
  size, so without the server that stays at its preview. The same holds for the viewer, which then says so.
- **[Versions](#versions) are drawn on the phone** when somebody looks at one: the tiles of the strip from the preview
  without its edit, shrunk to 768 pixels, and the one looked at as an edit is until the server has drawn it.
  Kept are the tiles in sight and that one picture, at most 2048 pixels wide or high; both go with the strip or when the
  photo changes. The photo in full size makes room for it, so an enlarged version shows the detail of a preview.
- **Offline:** edits, turns and the way back to the original wait for the server like other changes, and so do their
  undos. The phone draws the picture itself meanwhile, by the same numbers as the server: from the server's picture
  turned if that is all there is to it, else from the photo without its edit, which it takes from its cache, its own
  file or the server. The grid, the viewer and the faces follow at once. The server's own picture takes its place.
  What was loaded of a photo before its edit stays in use, so another look can be fitted to it without a network.
- **An edit the server refuses** as the photo was changed elsewhere meanwhile is not lost in silence: the app says so,
  at its next start if nobody was looking.
- **What the phone drew is a preview.** Sharing such a photo waits for the server, whose file would still show what the
  edit takes away, and so do adding and moving frames of faces.
- **Light and colour** set elsewhere stay when a photo is turned, cropped or straightened here, down to settings the app
  does not know. A new crop is cut from the server's picture, which has them, if that shows all of it; else the phone
  gives them to the photo itself, which it reads at no more than 12.6 megapixels. It keeps the tables of imported
  looks that it has shown. Without the table, or with a look only a newer version knows, the photo is drawn without light
  and colour until the server has drawn it, and says so; the editor shows it without the look.
- **Looks and presets** show as tiles of the very photo, one group of presets at a time, as on the desktop: fitted on
  the phone by `crates/editing`, offline too, as soon as a tile comes into sight. They are fitted by the server's
  thumbnail, or by the photo itself where there is none. The list of presets is kept for when the server is away.
  Saving light and colour as a new preset needs it; presets are imported and sorted in the web app.
- **A look over a selection** is chosen on the first photo of it, then fitted to each by the server's thumbnail in
  `crates/editing`, two photos at a time. All of them are saved at once at the end, so whoever stops it or an app that
  Android ends leaves nothing behind. The server gets the look in commands of 100 photos and fits it itself, which gives
  the same settings and replaces those of the phone. Undo takes back all of it, sent or not. Videos and photos edited by
  a newer version are counted as left out. Photos whose thumbnail nobody has are named and can be tried again; those the
  server has none of yet leave the command, which goes again for the rest. Where a photo cannot be turned, for being only
  on the phone or somebody else's in an album, it gets no look either.
- **Light and colour are copied and pasted** from the menus of a photo and of a selection, with the style in them and
  never with crop or turn. What was copied is kept in memory until the app ends or the user signs out, as somebody else
  of the household may sign in next. Nothing is fitted, so a command to the server holds up to 1,000 photos, and a photo
  edited by a newer version keeps the settings this one does not know.
- **The history** opens from the menu in place of the controls, so the photo stays in sight and shows what is tapped. It
  has the same words as on the desktop, from the same crate, and a picture of every state. A step since the photo was
  opened shows again; something saved earlier becomes a step of its own, which undo takes back, and nothing is saved
  before "Save". What was saved is asked for each time, so offline there are only the steps. The steps wait with the
  edit for the server, and an edit the server refuses with them goes again without them.
- **While a slider moves,** `crates/editing` makes a table with 33 steps a side for each frame, and a shader looks the
  photo up in it. The shader works out the edges of a subject as well, from the same numbers as the server, so they stay
  sharp in an enlarged photo. Before Android 13 an app has no such shader: there the processor draws the photo with at
  most a megapixel and a table of 17 steps. Once the finger rests, both use the table of the server. A photo in Display
  P3 is developed as such from the phone's own file, else from the server's preview for editors. The editor opens with
  the preview in sRGB and takes the other one, once it is there, while no slider is held. With a server that has none,
  and offline if it was never loaded, it stays with sRGB. The tiles of looks and of the history always do.
- **Other settings of a newer version** stay too. Turning keeps them, as the server adds the turn to what it has. The
  editor does not open such a photo, since it could not show what it saves; it says so and offers the way back to the
  original.
- **The original for comparison:** holding a finger on a photo shows it as it was taken, for as long as it is held; a
  tap on "Edited" at the top switches to it and back. Enlarged, it shows the same part as large, and can be
  moved on to what was cut off. It is the same picture the web app shows as the original, from the cache, the phone's own file or the server,
  and loaded ahead; until it is there the edited photo stays. A photo that is not edited says so. On a photo with
  motion, holding it plays that, so there it is the button alone.
- **Only on the phone:** what is not backed up cannot be edited, and the app says why: the edit belongs to the asset,
  which does not exist yet. No file on the phone is ever written to.
- An editor left by the back gesture asks before it drops changes, and one that Android ended comes back with its steps.

### Editing on iOS

The editor works as [on Android](#editing-on-android) and has looks, crop, light, colour, detail and masks so far. New
masks and shapes are gradients, circles, what a brush paints, the subject, the sky, one of several persons and what is
around these. Spots and red eyes that an edit has are drawn; the tools for them, versions and the history are still to
come. Where it is different:

- **The shape** of the sharpness, the vignette and the grain stays open until somebody closes it, also while other
  controls show.
- **In a list** of settings a finger that lands on the knob of a slider moves that, as everywhere on iOS; beside the knob
  it scrolls.
- **VoiceOver** enlarges the photo and moves it with actions, as two fingers are its own.
- **In full screen**, and on a narrow phone also without it, the icon to compare is missing: a finger that lies still
  does the same, and VoiceOver has an action for it. An iPad stays as it is held, as iOS turns no window there. iOS
  forgets how an app turned the screen, so nothing has to be given back at the next start.
- **An edit from the light of a RAW** opens only with that light. Where the server cannot say whether there is some, the
  photo stays closed and says so, as it would look different here from everywhere else.
- **Without the map of a subject**, the sky or a person the photo stays closed instead of showing without light and
  colour. It says whether the server cannot be reached, and then offers to try again, or has no such map. Until the map
  is here the grid and the viewer go on with the last picture there is.
- **What is looked for** in the photo shows in a card at its foot, with a button that gives it up, and so does why nothing
  came of it. Undo gives it up as well.
- **A person is chosen** in full screen and beside the photo as well, where the cut-outs stand below each other. The
  escape gesture of VoiceOver ends the choice first.
- **The tiles that improve** the sky, persons or the subject are drawn anew once the edit has rested for a moment, and
  only those that would show something else.
- **Close up** what shows is read from the file with some of what is around it, in no more detail than the screen has.
  After a change of its spots it keeps those it had until what the new ones show is read and drawn.
  It takes at most 32 MB, less on a device with less memory, and is let go of ten seconds after all of the photo shows or
  when iOS wants memory back. While the sharpness or the noise changes only what is in sight is drawn anew.

## Implementation

Choices made when building stage 1, with the reason for each.

- **Store:** `rusqlite` with bundled SQLite. Blocking calls run on Tokio's blocking pool, through
  one writer connection and a few readers. Migrations are numbered SQL pairs (up and down) embedded
  in the binary; a test migrates a database from every earlier version and back. Commits use
  `synchronous = FULL`: a phone may delete its copy once the server confirmed, so a confirmed write
  must survive a power loss.
- **Ids:** UUIDv7 as text, so ids sort by creation and can be made on the client for commands.
  Times are stored as Unix seconds and sent as RFC 3339 in UTC.
- **Library access:** every library lists its members, and a personal library has its owner as its
  only member, so the libraries a user may see are one lookup for every query.
  What a user sees is decided in one place, `db/sight.rs`: every statement that shows an asset, counts it or tells of it
  takes the condition from there, and a test fails when another names the memberships itself. Outside of it are what
  works for the server and not for a user (backup, command line, background jobs, the numbers for admins) and whether
  the server holds a file already, which goes by the library alone.
- **Hidden photos:** `hidden_assets` holds a mark for each user and asset, and the condition of `db/sight.rs` leaves the
  marked out, so it needs the user and no statement can forget them. `db/hidden.rs` alone sets marks, with those of all
  that shows the same, and looks again whenever an asset arrives, moves or joins a stack. A mark moves the sequence
  number, so whatever is counted once and kept is counted anew. The routes below `/api/hidden` are the only ones that
  tell of marked assets. They answer `403 confirmation_required` while the area is closed, whatever there is, and always
  `no-store`; all others answer 404 as for an unknown id, open area or not. A test walks all routes and commands of the
  OpenAPI document with a hidden photo and with none and compares the answers; it fails for a route nobody decided
  about. That an area is open is kept in memory, by session or device.
- **The key of a device** (`/api/hidden/key`) opens the area in place of the password. A device gets it inside the open
  area, once for each request and only for itself, and the server keeps a hash. The device keeps it where only the
  user's fingerprint gets at it.
- **Media tools as subprocesses:** `vips` for images, `ffmpeg` and `ffprobe` for video, `elea-raw` for the sensor data
  of camera files, `exiftool`
  (kept running with `-stay_open`) for metadata. A crashing decoder cannot take the server down, its
  memory is returned when it exits, and no C library is linked into the server. `exiftool` is the
  only reader that knows the Apple maker notes (Live Photo content id, burst id) and RAW formats.
- **Confined tools:** a tool runs as the user of the server and would reach every photo, the database and
  `secret.key` through a hole in a decoder. So each starts through `elea-confine`, a small program installed beside
  the server, which gives up everything the tool does not need and then becomes the tool:
  - Landlock leaves it the files it works on, read-only, a new empty directory for what it makes, and the programs,
    libraries, fonts and settings of the system. The server takes the results out of that directory. seccomp refuses
    sockets of every kind, signals to other processes and changes to the mode, owner, times and attributes of files.
    None of this needs privileges, a user namespace or a setting in Docker.
  - Files of the household are treated like those of guests: they come from messengers and the web just as well.
  - What a process may read is settled when it starts, and starting `exiftool` takes some eighty milliseconds, so one
    process reads many files: each up to 64 MiB is copied into a directory of its own, where no other file is, and
    after 100 files a new process takes over. That directory is in `tmp/` beside the originals, where Btrfs and XFS
    share the content instead of copying it. Larger files and those of guests get a process each.
  - What the tools make for the server is made in `tmp/` of the derived directory, which only the start of the server
    empties: the commands beside it, such as an export, leave it alone. So half a video goes with the next start after
    a crash. An export writes time and place into its copies in the target and removes its own leftovers there.
  - At its start `elea-confine --check` tells the server what the kernel and the container enforce. Only all of it
    counts as confined. Otherwise the tools run with what there is, the server warns in its log, and admins read it
    beside the switch for guests.

  | Kernel | What holds |
  |---|---|
  | Linux 6.2 or later with Landlock | all of it |
  | Linux 5.13 to 6.1 with Landlock, such as Debian 12 | all but one thing: a tool taken over could empty files, so it does not count as confined |
  | Without Landlock: older, built or started without it, as Raspberry Pi OS is, or behind a container runtime that refuses it | no network and no signals, but every file of the server is within reach |

  What stays open even with all of it: a tool can find out whether a path exists and how large the file is, use up
  memory and processor time until its time limit, and lie about the file it reads; an `exiftool` taken over sees and
  can misreport the files after it, 100 at most; and a hole in the kernel itself leads out.
- **Image:** Debian trixie with its own vips 8.16, ffmpeg 7.1 and exiftool. vips reads HEIC and AVIF
  through libheif, RAW only through ImageMagick's libraw coder: RAW files it decodes are opened with
  `magickload`, because vips' TIFF loader also takes TIFF-based RAWs (NEF, CR2, DNG, ARW) and
  returns only their small embedded preview. The LibRaw of Debian is too old for what develops the sensor data itself:
  of some cameras it makes wrong pictures without an error. So `elea-raw`, a program of its own around a newer LibRaw,
  is built from source, by the same script for the image and for development. It works in strips, which come out as the
  whole photo would, and so keeps a photo of 100 megapixels below 768 MiB. It gives linear light in the colours of the
  camera and says what it takes to read them. What it does not know, what is damaged or cut off and what would take more
  memory it refuses, and files of guests are not given to it. The camera straightened and cut its own picture without
  saying how, so `crates/align` finds that out by comparing the two, to half a pixel, and says when they do not belong
  together. Both `elea-raw` and the server are cross-compiled
  for arm64 rather than built under emulation.
- **Derived files:** thumbnails fit 512 px, previews 2048 px, both JPEG, which every client decodes
  fastest. Light versions are named by the hash of the video
  they come from, so an edit gets its own, and by how they were made, so all are made again when that changes; the old
  one stays until the new one is there. An empty file marks a video that is light itself. The pictures of an edit made in Elea carry an id that is new with every
  drawing, and the old ones go once it is done. The untouched photo beside the edit of a phone gets a preview when
  a client first asks for it. They live at
  `assets/<last two hex digits of the asset id>/<asset id>/`. A missing one is queued again when a
  client asks for it.
- **Light** is H.264 with 8 bits and 4:2:0 in SDR and AAC or no sound, in MP4 or QuickTime with the index in front, at
  most 12 Mbit/s: every client decodes it, and a connection of 20 Mbit/s brings it 1.6 times as fast as it plays. In a
  file of up to 4 MB the index may come last, since its end is there about as soon. Anything else is transcoded to at most
  1080p and 60 frames a second, tone-mapped to SDR, at constant quality with a bound of 8 Mbit/s, 5 for 720p and 2.5
  below, and a key frame every 2 seconds for jumps. Metadata such as the place is left out. A picture that is light
  already, with key frames at most 3 seconds apart, is copied with whatever the camera wrote into it, and only the rest
  made new. A job at the lowest priority looks for videos without a light version whenever the server starts.
- **Transcodes beside other work:** ffmpeg runs with the lowest priority, at most one transcode runs that nobody waits
  for, and all of them leave a place for other jobs, or one job runs beside them where there is only one place. Opening
  a video whose light version is missing moves that to the front; on a machine with one or two places
  it still waits for the transcode that runs.
- **Video playback:** `GET /api/assets/{id}/video?quality=light` gives a light video or, while it is made, `202` with
  `Retry-After`; it never changes to another file while a video plays, as `<video src>` could not tell. Without
  `quality` a client gets the original when it decodes the codecs it names in the URL, since `<video src>` sends no
  headers, and the light version otherwise, as before there was a choice. So a client plays the light address, takes
  the other one while that has nothing, and waits only if it cannot decode the original either; it asks nothing before
  it plays. `Elea-Has-Light-Version` on an original tells a client that shows the light one that there is a better one to
  offer. `ETag` tells the files apart: with `If-Range` or `If-Match` a client never mixes two of them. Probes are kept in
  memory by hash, so range requests do not rerun ffprobe. An asset that shows a photo plays the motion video of its Live
  Photo, one edited on the device before the original.
- **Video for others:** guests of a link always play a light video that tells nothing beside the picture and the
  sound, and so do members of an album who may not download, whatever they ask for. A light version that was encoded
  anew is one. Of an original that is light itself, of a clip inside a photo and of a light version whose picture was
  copied the server makes another copy without tags, further tracks and what the camera wrote into the picture (`SEI`
  and parameter sets), or encodes it anew where that cannot be taken out. The copy is made when somebody first asks,
  which takes about as long as reading the file, one at a time, so an album of many videos does not hold up the
  household. While it is made the answer is `202`, on a full disk `507` and after a failure `404`: never the original
  instead. Such a copy of a phone's recording may start at a key frame up to about a second later than the original.
- **Downloads by a link** that gives no originals (`originals` of the link, `linking` in `GET /api/server`) are that
  video, and of a photo a JPEG in quality 92 drawn anew in full size, which also gets rid of what a camera hides outside
  the metadata. The first guest who asks has it made, `not_ready` until then, and all links share it.
  - **Space:** these photos and the videos for others lie in `bare/` of the derived directory until nobody used them
    for a week. Nothing more is made for guests that would take them beyond 10 GiB, or a tenth of a smaller volume:
    `507`. Members are never refused for that, so they and what waits for guests already may take it a little further.
    What was not used for longest makes room, but nothing that was used within the hour, as somebody may still be
    loading it. Once space is low nothing more is made to be saved by guests either, as with what they send.
  - **Limits:** 8 files wait at most for the guests of a link and 64 for those of all, whether to play or to save.
    Beyond that the answer is `429` (`too_many_files`), and the web app asks again.
  - **Names** are the capture time by the clock there. Of several from one second the later ones are numbered, counting
    only what the link shows, so that no name tells of a photo that it does not.
  - **What still tells something:** the ID of an asset, which is in every address, and the `ETag` of a derived file hold
    the time when the photo arrived or the file was made. There is no `Last-Modified` on any answer to a guest.
- **Motion photos:** the server keeps only where the clip lies, its offset and length, and serves that range of
  the original: a second copy of a clip of several megabytes per photo would buy nothing, and the original never
  changes. ffmpeg reads the same range through its `subfile` protocol for probes and transcodes. No offset is
  trusted: an MP4 must begin there and end within the file, with its index and media data. A job looks through the
  photos stored before the server knew motion photos. It reads the kept metadata and opens only files that
  speak of a video; one it cannot read is tried again an hour later.
- **Storage:** an incoming file is staged in `tmp/` beside the originals, hashed while it streams
  and `fsync`ed; `tmp/` is emptied at start-up. Moving into place never replaces a file, and every
  decision of an import runs in the one write transaction, so two uploads of the same file at
  once make one blob and one asset.
- **Originals in a directory of their own** (`ELEA_ORIGINALS_DIR`): `originals/`, `tmp/`, `uploads/`, `imports/` and
  `guests/` are there, so a rename stays within one file system. A random number is in `elea-library.id` there and in the
  `application_id` of the database, and so in every snapshot. At the start they must match before the database is opened:
  no marker, another number, originals without a database, or files that are still only in the old place end the server
  with what to do about it, and change nothing. The marker is written under another name before the database gets the
  number and renamed after it, so a crash in between is harmless. A file named `originals` in the data directory keeps
  servers from before the setting from starting on an empty library.
- **When the directory is away:** a thread of its own reads the marker every 10 seconds, every 5 while it is away. A look
  that fails or takes over 30 seconds makes it away; disks that spin up take less. While it is, everything that needs
  originals is refused at once with `507 originals_unavailable`, which clients treat like a server that is out of reach,
  jobs on originals wait without spending an attempt, and a run of an import goes on later where it was. Before an
  original is noted as missing or deleted, the marker is read anew. Previews and the database never wait for it: files of
  the share are opened, read and closed on the blocking pool only, and work that began before the outage was noticed can
  hold a thread of it until the share answers.
- **Network file systems:** NFS has no rename that refuses to replace, so files get their final name by a hard link, and
  an "exists" for the server's own link, whose first answer was lost, is told by the inode. On a file system
  without hard links the server looks whether the name is free and renames, one file after the other, which is enough as
  only one server works on a library. Directories that cannot be `fsync`ed are left at that.
  Nothing relies on owner or permissions, which a NAS may map, and names a NAS uses for itself (`@eaDir`, `#recycle`,
  `#snapshot`) are passed over. `elea-server check-storage` tries these steps out.
- **Resumable uploads** follow the current draft's wire format. hyper cannot send `104`, so a
  client creates an upload with `Upload-Complete: ?0` and appends with `PATCH`. Parts are written
  to `uploads/<id>` beside the originals, which start-up keeps, and the bytes of a broken append
  are kept. The newest request for an upload stops an older one still writing. An upload belongs
  to its user and device, holds the answer of its import for repeats, and is removed a day after
  its last request by a job that looks again when it was used meanwhile.
- **Files of guests** are rows of `guest_files` in batches of `guest_batches`, apart from `assets`, with their bytes in
  `guests/<file>` beside the originals and thumbnail and preview in `guests/` of the derived directory. They arrive
  through the resumable upload. Whoever takes one in links the file into the originals, so that needs no second copy and
  works on a full disk, and it is placed in the library in the transaction that forgets the row. It is never paired with
  a photo of the owner. The daily tidying brings rows and files back together after a crash.
- **Imports of archives and folders:** uploaded files wait in `imports/<import>/<file>` beside the originals, through
  the resumable upload; the names are only rows. `import_entries` has a row per file found, with its outcome, which
  is written in the transaction that places the file. A run goes over what has no outcome yet, so it is the same after
  a pause, a crash or a full disk. One import works at a time on the whole server, the others wait.
- **Reading a Takeout:** JSON files are told by what is in them, since their names are translated and cut to 46 or 51
  characters. They join their photo by title, then by the forms Google cuts and numbers names in, across all parts;
  an edited version joins its original by the known suffixes of the languages, and only where the original exists.
- **Archives are not trusted.** No path from one reaches the file system: it is text for matching and display, and
  one that leads outside or is longer than 4 KiB is refused. Links are not followed, in archives or in the folder on the
  server, which is opened step by step without following any. An archive may hold 200,000 entries and unpack to 200 times
  its size (plus 1 GiB), the directory of a ZIP may take 64 MiB, its entries cannot share bytes, a stream ends where its
  entry said, and archives in archives stay closed. The work for a file does not grow with how many share its name,
  bytes or folder. ZIP64, Deflate64 and names in old encodings are read; an encrypted or damaged entry is reported and
  the rest comes in.
- **Jobs:** rows in a table with kind, typed payload, priority and attempts; the same work is queued
  once. Uploads come first, then the light versions of new videos, the backlog (the copies a leaving member keeps) and
  the light versions of older videos; work a client waits for moves up, that for a guest of a link no further than to
  the light versions of new videos. A failed job is retried after 30 seconds, four times as long each
  time, and fails for good after five attempts. Jobs running at a crash or shutdown run again; a
  shutdown gives running jobs five seconds.
- **The Jobs page of administration** shows the kinds that belong together as one queue: how many run, wait and failed
  for good, the last error, and whether they wait for space or the originals. An admin has a queue look for work now,
  tries again what failed, or pauses it. A pause outlives a restart. It lets what runs finish and holds back only what
  no member waits for: a video a member opens is still made, and models are still downloaded. Guests of an album link,
  who come behind the members, wait for theirs until the videos go on. Previews, copies, guests, snapshots and tidying
  up cannot be paused, as people or the safety of the library rely on them. Imports are started
  and stopped on their own pages only. What runs daily has its time and its switch there.
- **Daily jobs** are the snapshot, the scrub, an import run of each Immich source unless one is waiting or running, and
  the import of a server folder, which is off until an admin turns it on. Each is queued at backlog priority at its own
  time in the server's time zone, or at `ELEA_NIGHTLY_AT` (03:00 by default) where no admin set one. The database keeps
  for each the last day it was looked at for: a server that was down at that time queues it once when it is back, not
  once per missed day, and a new server, a changed time and a job turned on again wait for the next time. A time a DST
  change skips runs at the same wall-clock time after the change; one that occurs twice runs at the first. Where the
  clock of the browser shows another time, the web says whose time it is.
- **Snapshots** use SQLite's online backup from a connection of their own, in one read transaction (a consistent
  state that never holds up writers in WAL mode), 4 MiB per step with a short pause. The copy is written to a
  hidden temporary file in `<data>/snapshots/`, switched to rollback-journal mode so it is one self-contained file,
  `fsync`ed and renamed to `elea-<UTC time>.sqlite`. Only after that are snapshots beyond the newest 14 deleted. An
  admin can list them and make one at any time. The name of one made before going back ends in
  `-before-restore.sqlite`, so the mark is in every copy of the file and needs nothing in the database. With originals in
  a directory of their own, a job copies the missing ones of the newest 14 into `snapshots/` there, reads each copy back
  from the share and compares it. The admins hear of a copy that fails as of a snapshot that does.
- **Updates** of the schema run when any command of the server opens the database. The one that comes first takes the
  write lock, writes a snapshot that ends in `-before-update.sqlite`, and runs all migrations in one transaction; others
  wait and find nothing left to do. So there is no state between two versions: an update that fails, is killed or gets
  no snapshot leaves a database the older server still opens. A repeated attempt first deletes the snapshot of the one
  before, recognised as the newest one, made before an update, with the schema version the database still has.
- **Restore:** `elea-server restore <snapshot>` takes the data directory's lock (`elea.lock`, which a running server
  holds too), so it runs only while no server does. The data directory may have no database or one without accounts
  and originals, as a fresh server leaves it; the originals come from the file backup. The snapshot is copied to a
  hidden temporary file, checked for integrity, refused when a newer server wrote it and migrated when an older one
  did. Then every original it refers to is read and compared by size and SHA-256. What is missing or damaged is listed
  and the copy deleted; only a complete restore replaces the database. A restored database is also checked against the
  secret key: API keys of Immich sources and secrets of sign-in providers it cannot open are listed as a warning, since
  an admin can enter them again. Sessions, devices, open invitations and album links of the snapshot end: the backup may
  be older than the moment somebody was locked out, and devices must ask again what the server has.
  `elea-server verify` runs both checks on the live database, beside a running server.
  In the browser the same code restores while the server runs (`/api/invitations/{token}/backup`), as long as nobody
  has an account and only for an open invitation of an admin. The checked copy then replaces the content of the database
  in one transaction instead of the file. Missing originals stop it unless the admin goes on without them.
- **Going back** (`/api/admin/snapshots/{name}/restore`, how far it is at `/api/admin/restore`) needs a fresh
  confirmation of who the admin is, and one runs at a time. The copy of the snapshot is checked and migrated as in a
  restore, a snapshot of the present is made, and then one write transaction with the copy attached changes the running
  database; a crash leaves the old or the new state, and no restart or maintenance mode is needed. The snapshot decides
  what the library holds and who is in the shared one, the present who may sign in and how the server is set up, so
  nobody who was locked out gets back in; a test fails for any table nobody decided about. The comparison names those
  who become members again or stop being ones. Edits come with their history, and presets come as they were, both with
  the tables of their looks. Albums come from the snapshot, but whom they are shared with and what those people added
  is as it is now, and a share ends where the album of then would show its member a photo they do not see in it today.
  Every share and link of a smart album ends, as the criteria of then may match anything. What guests sent waits as it
  does now, and whether guests may add is a setting of the present.
  Assets that are only in the present stay in the library of their contributor or the shared one and go into an album
  per contributor; those that were already deleted when the snapshot was made go to the trash. Assets none of whose
  files is left are left out, and the devices that sent them are revoked, so that they ask again. Every sync cursor
  from before is answered with `410 resync_required`: clients read everything anew and never trust what they knew to
  be stored.
- **Export:** `elea-server export --library <personal:username|shared> [--link] <target>` reads the database a page at a
  time beside a running server. Folders are `YYYY/MM` by local capture time, `undated` without one. Each file keeps its
  original name, made safe for every common file system (no path, control or reserved characters, no leading dot, no
  device names, at most 200 bytes); a second file of an asset with the same name gets its role after the stem, the
  newest `.xmp` file going first, and an asset whose names are taken gets ` (n)` on all of them, so its files stay
  together. The sidecar `<file>.json` holds capture time with offset and source, caption, favourite, stars, keywords,
  archive state, location, camera, contributor, the settings of an edit with its history, whether time and place were
  corrected, the names of the people in the photo, without where their faces are and without embeddings, and each file's
  role and SHA-256; the tables of imported looks the edits use are in `looks/<sha256>.cube` and the maps of the subjects
  their masks are of in `subjects/<sha256>.png`; the export of a personal library also names the albums that hold the
  asset, the owner's and those shared with them; the shared library belongs to several people, who do not know each
  other's albums, so its export names none. The full-size picture of an edit, light and colour included, is copied beside
  the original as `<stem>.edited.jpg` and named in the sidecar with its SHA-256; the sidecar says `pending` or
  `failed` instead when it is not drawn. The copy gets capture time with offset, position and camera as the library
  shows them, corrected ones included, and nothing else of the original; the server's own picture has none of it,
  since album links hand it out. Where they cannot be written the picture goes out without, and the sidecar says
  `metadataFailed`. A rerun replaces it when the edit or one of these changed and removes it with the edit, unless
  somebody changed the file. A manifest in the target makes reruns copy only what is new and move what changed month;
  the export never overwrites or deletes a file it did not write, and leaves the files of assets that left the library
  or went to the trash. `--link` hard-links instead of copying when the target is on the same file system and makes
  the originals read-only, since a linked file is the original.
- **Export in parts:** `POST /api/exports` prepares one library of the user in parts of 100 MB to 100 GB. Preparing
  writes down below `exports/` in the derived directory which files and sidecars each part holds; the parts are never
  stored, as that would take the space of the library a second time. Each is a stored ZIP put together from the
  originals while it is downloaded, always the same bytes, with a known length, a strong `ETag` and ranges, so a
  download that broke off goes on. An asset is never split, one larger than a part has its own, and each part lists the
  SHA-256 of its files below `checksums/`. The table of an imported look is in the first part with a photo that uses it;
  it is written down when preparing. The parts are the library at the moment of preparing: what arrives later is not in
  them, moves change nothing, and what the user no longer sees or the disk no longer has is left out, which changes the
  `ETag`. The pictures of edits stay too: an export has copies of them for as long as it is kept, with time, position
  and camera in them as above, so later edits change nothing. Their size counts when the free space is checked before
  preparing. One with hidden photos is `locked` in the list while their area is closed, without a number or a size,
  and its parts are refused; a download that runs already goes on to its end. One export per user and library is kept,
  for 30 days, and one prepared at a time. Only its user fetches it (`404` for others), at most 4 parts at a time, and
  a download ends when the session or device is signed out.
- **Download:** `POST /api/downloads` checks that the user sees every asset and keeps the list for 10 minutes under
  an id, at most 16 per user; `GET /api/downloads/{id}` streams a stored ZIP (ZIP64 where needed, CRC in data
  descriptors) with a known length, no copy on disk, at most 4 at a time per user. Each file is the original of the
  resource the asset shows, or the edited picture, named after the file the asset arrived with and the extension of
  the one it shows, made safe as in the export; names that clash regardless of case get ` (n)`. Assets the user no
  longer sees are left out, and the response breaks off when its session or device is signed out or the server stops.
- **Copies to pass on:** `POST /api/copies` orders copies of up to 500 assets, `GET /api/copies/{id}` says how many are
  made, `GET /api/copies/{id}/archive` gives all as a ZIP and `GET /api/copies/{id}/files/{assetId}` one of them as soon
  as it is made. A client offers them where the server reports `copying` (`GET /api/server`). They are the photo or
  video as the library shows it: edited, trimmed, never what was cut off. An edit or a part that could not be made fails
  its copy, and no original takes its place.
  - **What they tell** is listed, not what they leave out: when the photo was taken by the clock there, artist and
    copyright of its file, and the colour profile. With `keepPlace` also the position and the offset from UTC, which
    alone names the part of the world. Never the camera, the lens, names, keywords or captions. Only the name of the file
    stays, since the user chose or sees it. Of a Live Photo the still picture is copied.
  - **Photos** are drawn anew as upright JPEGs, in full size or with 2048 or 4096 pixels on the longer side; none is
    enlarged. So nothing of a file, its maker notes or a clip behind it gets into its copy. The smaller size is taken from
    the preview.
  - **Videos** in full size have the picture and the sound as they were recorded, and no other track: phones, drones and
    action cameras write their position into tracks of their own. Camcorders write it among the pictures (SEI messages),
    which is taken out of H.264 and HEVC. Of a codec for which that is not known, such as AV1, and at the smaller sizes a
    copy is the light version, from which the same is taken out.
  - **Versions:** an order of a single photo can name the states to copy it in: the original, what the photo shows, and
    those kept as versions, from level 2 of `copying` on. It tells them by their settings, not by their names. A name may
    be another state's by now, and what a crop hides must not get out that way. So a state that was dropped meanwhile is
    refused (`version_not_found`), and whoever does not see the photo gets the same answer. The server draws a state that
    does not show for the copy alone, into the directory of the order, and removes the picture at once. The name of a
    version is a note to oneself: files are numbered in the order asked for, `IMG_0001-2048.jpg`,
    `IMG_0001-2048 (2).jpg`. For a single photo with versions the apps show its states as tiles to tick. At first only
    what the photo shows is ticked; that alone is ordered without `versions`, which every server knows.
  - **A line of text** of up to 80 characters stands in the lower right corner of photos. It comes from a person, so it is
    checked at the API and set by vips in its confined process, with a font of the server and only with characters which
    that has; `text_not_drawable` refuses others, such as emoji.
  - **Turns:** the copies are jobs at the priority of edits, one photo each. One is made at a time on the whole server,
    orders take turns, and after each copy it is the turn of what a user just added. So the edit of somebody else waits for
    one copy at most, and a backup gets on while hundreds are made.
  - **Space:** they lie in `copies/` of the derived directory, count as derived files there, and are looked at against the
    free space before each one. When it runs short the order ends with `insufficient_storage`, over 4 GiB for a user with
    `copy_too_large`, and what was made goes. An order nobody asked about for 2 minutes is given up; finished ones go
    10 minutes after the last request. A user has at most 4. None outlasts the server.
  - **Who sees them:** whoever ordered them. That they see each photo is checked when it is ordered, before it is copied,
    once all are made and when it is fetched. A photo in the trash is still copied.
  - **What is missing** in the end is told: a photo of which no copy could be made with the name it arrived with and
    whether it is in the trash, one that is gone or that the user no longer sees only by its number. The web names the
    first three in its message and lists all in a dialog, each with the way to it.
  - **On the web** the dialog says what applies to the photos and videos chosen. The browser remembers the size and the
    text, but never that the place was kept. The order goes on after the dialog closes: a message on every page shows how
    far it is and cancels it, and the browser asks before the page is left. The page asks at least every 5 seconds, which
    a tab in the background stretches to a minute. One copy is saved as a file, several as a ZIP, and what is made stays
    on the server until it runs out, so that it can be saved again.
  - **On Android** the copies go to another app like what is shared, only of what is backed up. The phone first sends
    what waits for the server, or a copy could show what an edit took away. It remembers the size and the text with the
    account. A dialog shows how far it is; cancelling it lets go of the order. Connection errors are bridged for 2
    minutes. Android stops an app nobody looks at, and the server then gives the order up: the app orders again when it
    is back. Once all copies are on the phone, those on the server go. If some could not be made, it says how many
    before it shares the others.
  - **On the desktop** a dialog asks as on the web, and the computer first sends what waits for the server. It remembers
    the size and the text with the account. A single copy goes where the user saves it, several into a folder they
    choose, as files and not as a ZIP. A file that is there is never replaced: the new one gets a number. It has another
    name until it is whole, so that a full disk or a cancel leaves nothing half. Connection errors are bridged for 2
    minutes, and copies the server gave up are ordered again. In the end it says how many are there and how many are not,
    and goes on with those when asked.
- **Scrub:** a daily job reads the originals read longest ago, never read ones first, up to a thirtieth of all
  bytes and at least 1 GiB, so each original is read about once a month. Per original it records when it was read,
  when its bytes last matched, and what is wrong: missing, wrong size, wrong hash or unreadable. Admins see the
  problems; the scrub never repairs, and a problem clears once the original reads intact again.
- **Disk space:** the server never fills a disk to the end, where SQLite and everything running would fail at once.
  Of the volume with the data it keeps a reserve free of 2 GiB and the size of the database, the room the journal and
  the daily snapshot need. Work stops in an order: 3 GiB above the reserve the derived files wait (thumbnails,
  transcodes, models, search index, faces, text, map tiles), at the reserve uploads (`507 insufficient_storage`, before a
  byte is read when the length is known) and imports, while exports beside the data stop there too and a
  snapshot is still made as long as 1 GiB remains after it. Long work looks again every 64 MiB. Waiting jobs spend no
  attempt and go on by themselves within a minute of space being free. A derived directory on a volume of its own has
  its own 2 GiB and never stops an upload. Originals on a volume of their own keep 2 GiB there, and uploads stop when
  either that or the volume of the database is full. A file system that does not tell its free space stops nothing.
  The storage page of administration shows how full the disks are and what the server's files take up, added up in
  the background and kept for ten minutes, since a large library has a million derived files.
- **Alerts** (`alerts` of `/api/me/notices`) tell people what needs their attention without a log: once when it
  begins, again only when it gets worse than what they were told, and gone when it is solved. The server looks every
  minute and writes only when something changed. Admins hear of a disk that fills up (until a tenth more than the
  threshold is free, so it does not come and go), of originals out of reach for five minutes, of a daily snapshot that failed or is missing for 48 hours (an hour
  after a start at the earliest, as a server that was off makes up for the night first), and of originals the scrub
  found missing or damaged, with more of them as news also after some were repaired. Each marks them as seen for
  themselves. There is no switch for them: what is solved goes, and a phone can be said to be no longer used.
- **Silent devices:** only its owner hears that a device stopped backing up, and only one that did regularly, on five
  days or more over at least two weeks. It is silent after three weeks without any request, which covers holidays, or
  after three times its usual pause between days with a backup when that is longer, so a tablet that backs up once a
  month may rest for three. A device counts as replaced, and nobody is told, when its owner backs up from another one
  of the same platform that signed in no more than a week before the old one's last request, or later. "No longer used"
  on the account page or in the alert ends it until the device backs up again; signing it out ends it for good. For
  this the server counts the days on which a device asked `POST /api/uploads/check` or sent
  `PUT /api/devices/current/backup`, by which apps report what is waiting, refused and left out. The account page shows
  it with each device; an older app is known by its checks alone.
- **Commands** are one tagged union on one endpoint. Each is validated, applied and recorded with a
  hash of its parsed content in one write transaction, which takes one sequence number for every row
  it changes; only rows whose value changes get it.
- **Tombstones** are rows of their own tables with sequence number and time: an asset that leaves a
  library records the library, a member who leaves the library, and dissolved stacks, deleted albums
  and assets taken out of an album their owner. Pruning those older than 90 days moves the sync
  horizon to the highest number it deleted.
- **Sync** reads each page from one snapshot. Per library, assets older than the user's membership
  come in id order at the membership's number, newer ones from the `(library, seq, id)` index.
- **Event streams** wake on every committed change and on every sign-out, then read the user's highest sequence number
  with the same queries sync uses, at most twice a second, and check that the stream's session or device is still live.
  A change to an invitation stores its sequence number on the invitee and on the library, a change to a group of
  suggested duplicates on its library, new contribution rules and changed album links on their user, a change to a
  shared album on its owner and members; a library's number counts for its members, and an asset in a shared album for
  everybody in it. That tells a member that something about such a photo changed, not what.
- **Shared albums:** `db/album_access.rs` alone decides who sees what in an album; every other query filters by
  library. A test walks all routes and commands of the OpenAPI document as a member and compares each answer about a
  photo of the album with the answer about one that does not exist; it fails for a route nobody decided about. The
  person who added an entry is a column of it, so leaving, disabling and moving need no bookkeeping.
- **Smart albums:** `albums.rule` holds the criteria as JSON, and `db/album_rules.rs` turns them into a view of the
  timeline each time, with the owner's eyes; no list of matches is stored that could go stale. `person_successors`
  records whom a merged person became. `db/album_counts.rs` counts all albums of a list at once, the smart ones of an
  owner in one pass through their libraries, and keeps counts and covers in memory until the server's sequence number or
  the day changes. Any change to the owner's photos wakes the members of a smart album, one to people only when the rule
  names some: that tells them when, not what.
- **Purging** an asset, from the trash when its time is up or deleted for good, deletes its rows
  (resources, keys, album entries, what an import applied) and records its tombstone in one
  transaction, and queues its derived files and every original no resource needs any more. A job
  removes them, checking again in a write transaction that no blob row came back for an original,
  and an import checks that its original is still there in the transaction that uses it. A crash
  leaves at most a queued removal, never a row without its file. A job that writes derived files
  checks after writing, in a write transaction, that its asset still exists, and else queues their
  removal again, so files finished after a purge do not stay. An original goes a day after its
  last asset, so a file backup taken within a day of a database snapshot holds every original the
  snapshot refers to.
- **Files deleted for good** are remembered by hash, so that a second phone or a new sign-in does not bring them back:
  the upload check answers `deleted`, and the imports skip them. The record is kept per user, not per library,
  and belongs to who decided: who deleted the asset for good, or who put it in the trash until its time was up. In the
  shared library one member's deletion therefore never keeps another's phone from backing up its own copy. A file that
  any library the user sees still holds is found as before. Uploading a file by hand forgets it, and the account page
  forgets all of them at once. A hash says that somebody had a file, so nobody else is told, admins included. It stays
  as long as the account does, since a phone may keep a copy for years; leaving or dissolving the shared library
  changes nothing, as the decision was the user's own.
- **Duplicate finder:** a job after each derive, and hourly for the backlog, checks assets whose
  hash or library changed since their last check, 1,000 at a time. Two photos match within 4 of 64
  hash bits when both capture times from metadata agree (UTC when both know their offset, else the
  wall clock; to the millisecond when both have it), within 3 bits when either lacks one, never
  when the times differ. The times are those of the files, so a correction neither hides nor makes a
  match. Aspect ratios must agree within 2 %, the thumbhash colours on an 8 x 8 grid within 6 of 255
  on average, which keeps exposure brackets and colour edits apart; videos also by duration within
  200 ms. A group takes only assets that match every member, closest first, at most 12; an asset is
  in one open group. The groups are found while others write; the short transaction that writes
  them compares their members once more, and an asset that no longer goes with just those found is
  left for the next run. Groups are kept after a merge or dismissal, so those assets are not
  suggested together again. A merge that changes the capture time marks it fixed, so reading the
  files again does not undo it; a location it takes over is fixed the same way.
- **Corrections** are the columns of the asset with a flag each, `capture_fixed` and `location_fixed`; a fixed location
  that is empty is a removed one. Resources keep what the files say. Each correction is a command that remembers what
  it replaced per asset, so `undoCorrection` restores exactly that for as long as the command is kept. An asset
  corrected again since keeps the later correction; one in the trash is undone too, one the user no longer sees is left
  out. Times from 1800 to tomorrow and offsets of up to 14 hours are taken.
  The web app and the desktop app correct from the details, the context menu and the selection (T for the time, L for
  the location), show the first and last result before saving and offer the undo in their message. A stack's tile stands
  for all its assets.
- **Maintenance** is queued hourly at backlog priority: forgetting old commands, tombstones and
  seen notices, purging the trash, removing files, looking for duplicates, naming places and looking
  for the videos inside photos stored before and for what kind of photo those are.
- **Places:** the populated places of GeoNames (`cities500` with the regions of `admin1CodesASCII` and the German and
  English names of `alternateNamesV2`, CC BY 4.0, credited in the README and wherever clients list places) are embedded
  in the server, about 227,000 in a 5.5 MB file that `scripts/places-dataset.py` builds and that records the date of its
  download. Parts of a city and places that no longer exist are left out. A grid of 1° cells finds the nearest place to
  a position in 11 µs on average and takes about 7 MB of memory; nothing is fetched at run time. An asset more than 25
  km from every place, or without a position, has none. A job after each upload, merge and corrected location, and
  hourly for the backlog, looks up assets not yet checked, 200 at a time; a server with another version of the dataset
  checks every asset again. Places are rows of their own under their GeoNames id (city, region, ISO 3166 country code
  and position), and an asset refers to one. City and region are the dataset's names, and `de` beside them has the
  German ones where a place has others, which is about 2,700 places and 1,270 regions. Everybody gets both, and the
  client shows those of its language and names the country itself; what is stored, such as the rule of a smart album,
  names a place by its id. Towns in countries where the dataset lists German names of another time as current ones are
  shown with them only from 80,000 inhabitants. Sync carries an asset's place, album links never. `GET /api/places`
  lists the places of the timeline of a scope with count and cover, and the timeline filters by place. Each counts what
  the timeline shows of it: a personal copy steps back only for a shared one from the same place, and a stack across
  places counts at each. `GET /api/places/search` finds places of the dataset by how their German or English name
  begins, also a former one such as "Breslau", whatever its case and accents, the most populous first, then those of
  the regions of that name; a region or country code after a comma narrows them.
- **Map:** the web app's places open on a map, as the desktop app's do, with a switch to the grid that each browser
  remembers. Places are pinned at their own position, not at the photos'; places whose markers would overlap share one
  with the cover and count of the most photographed, and choosing it zooms in until they part. The view is kept in the
  address, so going into a place and back returns to it. The map is Leaflet (BSD-2-Clause), loaded only with the map.
  The browser never asks a stranger for tiles, which would tell them who looks at which areas:
  `GET /api/map/tiles/{z}/{x}/{y}` serves signed-in users and apps, album links never. The web app asks for them in its
  theme and language and with twice the pixels for a dense screen, and replaces them when the theme or the screen
  changes. Until they are there, the ground is the colour of the land on them; around the whole world it is that of the
  sea. A corner of the map names OpenMapTiles and OpenStreetMap when it opens and opens the credits in full with their
  links. Once the user moves or zooms the map, the names fold up into the icon beside them, as the attribution
  guidelines of the OpenStreetMap Foundation allow; they are back when the map opens again. A map that moves by itself,
  to fit what it shows, keeps the names.
- **Drawing the map:** the map is quiet, nearly without colour, so that the photos on it stand out: ground, water and
  woods, roads by class, borders and the names of places, those of streets only close by, no shops or sights. The server
  draws it with `crates/map`, light and dark (`theme`), with German or English names (`language`) and for dense screens
  with 512 px (`scale=2`); without parameters a tile is light, English and 256 px. The data are the vector tiles of
  OpenFreeMap in the schema of OpenMapTiles, © OpenMapTiles, © OpenStreetMap. OpenFreeMap is free, needs no key and
  allows caching. Beyond its last level, 14, the server draws the same data larger, up to 19.
  - *Why on the server:* all three apps show the same map with the code they have for pictures. MapLibre would be a
    heavy dependency with a renderer of its own in each of them. Finished quiet tiles are no way out: CARTO needs a key
    and forbids caching on a server, Stadia needs an account.
  - *Names* cross the edges of tiles, so each must come out the same on both sides. Which names win depends only on
    those that both vector tiles hold; a name whose fate depends on anything farther away is left out. Four tiles are
    drawn at once from one vector tile. Names of streets and rivers, which a vector tile holds only for itself, stay
    within it.
  - *Foreign data:* a vector tile is read by little code of our own, with limits on its size unpacked, its objects and
    points. A general protobuf decoder would first build all of it in memory, many times the size of the tile.
  - *Fetching:* once a day the server asks for the current edition of the tiles, about one a week. It fetches four at a
    time at most, with a User-Agent naming the app only. Vector tiles and pictures stay in the derived directory until a
    newer edition replaces them, at most 256 MiB, the least recently shown go first. While OpenFreeMap cannot be reached,
    old ones are served. At most half of the processors draw, four at most. OpenFreeMap is one constant, not
    configuration.
- **Memories:** the memories of a day are the earlier years in which assets were taken on that day of the same month,
  one memory per year, the latest first. The day of an asset is the local day of its capture time, as the timeline
  groups it, not the day in UTC. A memory holds what the library view of the timeline shows for its scope and in the
  same order: a stack counts once, on the day of the asset it is shown as, and trashed and archived assets are left
  out. Assets without a capture time are left out too, as the day they arrived says nothing about the day they were
  taken. In a common year the memories of 28 February also hold what was taken on 29 February, so those photos come up
  every year; in a leap year each of the two days has its own, and on 29 February only leap years have a memory.
  The cover is up to three assets, favourites first, then the newest. The client sends the day it is where the user
  is; the server never takes it from its own clock. `GET /api/memories` answers with year, count and cover,
  `GET /api/memories/{year}` with the assets in pages. Nothing is stored: each year is one range of the timeline's
  index, about 10 ms for a day in 25 years of 200,000 assets on a desktop computer.
  The web app shows today's memories in a row of cards above the newest photos, for the library chosen there, and none
  when there are none or they cannot be loaded. The timeline waits for their first answer, so nothing moves down; the
  day changes at midnight in an open tab. A memory opens on a page of its own, whose address names the day it is
  remembered on, so it stays the same after midnight.
  The Android and desktop apps compute them from their local store by the same rule and without the server, so they
  are there offline as well. On the phone, files it has not backed up yet belong to them by the date the timeline
  places them at.
- **Collections:** `db/collections.rs` turns each into one condition on an asset, which the timeline, the search and
  smart albums share, so nothing is stored that could go stale. `GET /api/collections` lists those of a scope that hold
  something with count and cover; `collection` narrows the timeline and the search. Counting them all takes about a
  second for 200,000 assets, so the answer is kept like the counts of smart albums. What only the files say is in the
  table `asset_traits`, written on arrival and kept through moves and copies:
  - **Selfies:** the lens is a "front camera" or "front TrueDepth camera", or Apple's `CameraType` is front. Samsung
    names no lens but adds a block to the end of the file.
  - **Panoramas:** Apple's `CustomRendered` 6, a `GPano` projection, Google's special type, `IsMergedPanorama` of
    Lightroom, and the panorama fields of Sony and Fujifilm. A wide picture alone is none.
  - **Screenshots:** Apple's comment says so. Elsewhere it is the name a system gives them, unless a camera is named.
  - **Photos from before** wait in `asset_traits_pending`. A job looks at 200 at a time, the newest first, goes on after
    a restart and lets other jobs go first. It reads the metadata stored with them and opens only files of Samsung.
- **Trips:** a job looks for them once an hour, for each user in whose libraries something changed, with the rule in
  `trips.rs`. It goes through 200,000 photos in a quarter of a second. The table `trips` keeps only who was away when, the
  name and whether the user hid it. What a trip holds is one more condition of the timeline, and its days are told only as
  far as the user sees something from them, so it never tells of photos they do not see any more. A trip found again is
  the one it has the most time in common with, first among those with a name or hidden.
- **What photos show:** a linear rule for each kind on the embedding that smart search has of a photo anyway, so no photo
  is looked at again and nothing more is downloaded. `scripts/contents/train.py` learns the rules from 11,725 photos
  that are free to use; its lists say where each is from and what it shows, and hold no photo. A threshold is as low as
  99 % precision on photos not taught with and a single mistake among everyday photos allow.
  - **Measured** on photos held out until the end: 211 of 235 documents are found, 50 of 50 receipts, 19 of 35 pages of
    handwriting and 77 of 89 illustrations, with three mistakes in about 3,000 photos, two of them receipts that count as
    receipts, and none in 2,000 everyday ones. The numbers for documents flatter: 199 of the 235 are from two sets of
    much alike papers taken with phones, and of the other 36 photos 18 are found. Missed are pages of magazines and books,
    certificates with pictures and papers seen from the side, and of handwriting cards, whiteboards and sheet music.
  - **Storage:** `photo_contents` holds what a rule found, `content_choices` what somebody said, and `asset_traits` what
    follows from both. A new rule or a new search model has a new name, so every photo is sorted again.
  - **The job** sorts 500 embeddings a run, after everything else. In a generated library of 200,000 photos it takes 24 s
    on a desktop processor for all of them, 0.14 s at most for one run. Meanwhile the timeline opens as fast as before, in
    0.18 s, and marking a favourite takes 6 ms at most.
- **QR codes** are read by `rxing` (Apache-2.0) in an `elea-ml` of its own, confined like the other and with less memory:
  it is code that works on what strangers put into a picture, and one that crashes it or keeps it busy interrupts no
  search. It gets previews of the server, refuses pictures above the size `elea-ml` takes, and has 30 s for one. A photo
  at which it fails twice while it can read another is left out. It needs no model and goes on without smart search. The
  reader looks at the full size and at half of it, 12 ms a photo on a desktop processor, and read 104 of 178 photos of QR
  codes from Wikimedia Commons. Bar codes are left out.
- **Smart search model:** SigLIP 2 ViT-B/16 at 224 px (Apache-2.0), whose text tower reads German as well as
  English, so a query needs no translation. `scripts/siglip2-model.py` exports both towers from pinned weights to
  ONNX and quantises them to int8, except the MLP output projections, which int8 breaks (cosine 0.85 against f32);
  the rest keeps a mean cosine above 0.99. The files, 590 MB, are release assets of the project, not part of the
  image: the server downloads them on first use from one fixed address (`ELEA_MODELS_URL` for a mirror), checks size
  and SHA-256 before it moves them into `<derived>/models`, and `elea-ml` checks the hash again before every load.
  `elea-server import-models` takes them from a directory instead. A file found damaged is downloaded again.
- **`elea-ml`** runs the models on ONNX Runtime, loaded at run time from `ORT_DYLIB_PATH` and pinned by SHA-256 in
  `scripts/onnxruntime.sh`, as a child process of the server, so its memory comes back and a crash leaves the server
  running. Calls and answers are JSON frames with a 32-bit length prefix over standard input and output. A process
  that stops, times out or answers something unreadable is killed and its open calls fail; the next call starts a
  new one after a pause that doubles from 0.5 s up to 5 minutes, and the admin page shows the last crash. The image
  tower is loaded while indexing and unloaded after a minute without work, the text tower on the first search and
  after five minutes; the process ends after ten. It takes about 350 MB while indexing, 1 GB with both towers.
  When memory runs out all the same, the kernel ends `elea-ml` before the server. If that happens over a subject, the
  user reads that memory was short, there is no pause, and jobs whose photo it had open too try again ten seconds later
  without it counting as a failure. The server sets glibc's allocator for it to give blocks from 2 MiB on back at once,
  as it would keep them otherwise: that saves a third of the memory and no call becomes slower.
  Microsoft's builds of ONNX Runtime send usage data to Microsoft unless `ORT_DISABLE_TELEMETRY` is 1: the server
  sets it, and `elea-ml` refuses to load the runtime without it. It only opens previews the server made itself, never a
  file as it came, and is confined all the same as the media tools are: it reads the derived files, writes nothing and
  has no network.
- **Face models:** InsightFace's `buffalo_l`, of which `elea-ml` runs the detector (SCRFD-10G) and the recogniser
  (ArcFace, ResNet-50, 512 values a face). They are licensed for non-commercial research only, so nothing is
  downloaded, looked for or stored until an admin turns faces on and accepts that licence in the same step. The
  archive comes from InsightFace's own release (289 MB, one constant, no mirror), checked by size and SHA-256, and
  `import-models` takes the archive or the two files. `ELEA_MODELS_URL` does not apply, as a mirror would publish them
  again. Turning faces off stops the work, and the people found so far stay; deleting what was found is a step of its
  own.
- **Subject model:** BiRefNet lite (Swin-T, MIT) finds the subject of a photo at 1024 px. As its author publishes it, it
  needs 6.2 GB of memory. `scripts/subject-model.py` rebuilds it with the deformable convolutions of ONNX, the large ones
  row by row, which gives the same maps with 1.35 GB. Every weight of the result is a piece of the published file, so the
  repository holds a recipe of 24 KB instead of the project publishing a model: the server downloads the published file
  (224 MB, from its release or `ELEA_MODELS_URL`), checks it, joins the pieces to a file of 181 MB, checks that and removes
  the first. For another version of the model, run the script on its file as its docstring says, and put the sizes and
  hashes it prints and a new `id` into `crates/server/src/subjects/mod.rs`.
- **Finding a subject:** `POST /api/assets/{id}/subject` looks at the 2048 px preview, always the unedited picture, when
  an editor asks, never for a library on its own. It answers with the name of a map, or `null` for a photo without a
  clear subject: when less than 1 % of the photo belongs to it, or when the model is sure of less than 90 % of what it holds
  possible, as in a landscape. In doubt there is a map, as whoever asks sees it and can take it back. Of 105 free photos
  83 got one, about four of them of something nobody would call the subject. Of the 22 others one clearly has a subject,
  the earth before black.
  - **Maps** are PNGs in 8-bit grey of the shape of the photo, 512 px long, in the database and so in every snapshot.
    The SHA-256 of the PNG is the name, and an edit names it: whatever is found later, by another model or in a preview
    drawn anew, an edited photo stays as it is. They go only with the photo.
  - **What was found** is kept for the photo with the model and the SHA-256 of the preview it was read from, that there
    was nothing as well. So the same picture is looked at once, and one that is drawn anew, as when a RAW is developed
    better, once more.
  - **One at a time.** Who asks about a photo that is being looked at waits for the same answer. A user may have 3 photos
    waiting and all together 12; beyond that it is `429 too_many_subjects`. A search that has begun goes on when the
    client gives up, and its answer is kept. One that still waits its turn gives up its place at once when nobody listens
    any more, and whoever asks again queues anew.
  - **Memory:** running the model takes 1.4 GB for a moment and 350 MB between two photos. `elea-ml` lets go of the other
    photo model first, then of the text tower if that helps, and does not load the model with less than 1.5 GB free, nor
    run a loaded one with less than 1.1 GB: the answer is `503 not_enough_memory`. What the machine has available counts,
    or what the limit of the container leaves, where files the kernel keeps in memory count as free. Indexing gives way
    for up to 30 s. In a container of 1.52 GB photo after photo goes through, those of 4096 px as well. The whole server
    with search, faces and text on, 36 photos of 24 megapixels arriving, takes 2.4 GB at most in a container of 4 GB, and
    a subject 9 s on four processors; it works with 2 GB too, and with 1.5 GB only subjects are refused.
- **Sky models:** two small models find the sky (272 MB, both MIT), as neither is enough. EoMT small, trained with COCO,
  tells what is where in a photo at 640 px, but its edges are rough at twigs and leaves. The sky segmentation model
  (U²-Net) draws fine edges at 320 px, but takes other bright and even things for sky, up to 87 % of a photo without any.
  So its map counts near what the first one takes for sky, and between leaves where the sky is clear elsewhere. Of 83
  photos, 32 with sky and 6 doubtful ones, every sky was found and one without was taken for it, an aquarium. Less than
  1 % of a photo is no sky. Fog behind bare trees is found in part, and a sky that a window mirrors counts.
  - **From where:** both come from Hugging Face, pinned by commit, size and SHA-256. EoMT is published as weights only,
    so as with the subject model the repository holds a recipe, of 40 KB and without any weight: `scripts/sky-model.py`
    exports the model, and the server joins the pieces. Its answers are those of the published model in PyTorch.
  - **One after the other:** `elea-ml` lets go of each model before it loads the next, and keeps none, as loading takes
    less than running. On two cores of a desktop processor a photo takes 1 to 2 s and `elea-ml` 400 MB at most; it does
    not begin a model with less than 600 MB free. A photo without sky needs only the first one.
  - **The same rules** as for the subject hold for asking, `POST /api/assets/{id}/subject?kind=sky`, and for what is kept;
    a photo has a finding and maps of each kind. They share the setting, the turn and the limits of who waits.
  - **Nobody downloads it unasked:** turning the setting on fetches all models. Where it was on before, the page for
    admins says what is missing and how large it is, and one click fetches it. `sky` of `GET /api/server` tells apps
    whether the models are there, so none offers what would fail.
- **Persons:** the first of the sky models, EoMT small, also tells the persons of a photo apart, each with a map of its
  own, so this needs no further download and no setting of its own. It says where somebody is and never who: it has
  nothing to do with finding faces, keeps no feature of anybody and works where that is off.
  - **Who counts:** at least 0.5 % of the photo, a tenth of its longer side, and a model that is 85 % sure. Of two
    findings that share more than 60 % of the smaller one, the surer one stays. At most 10 are kept, the largest, in the
    order from left to right. A pixel goes to whom the model gives the larger share, which keeps heads apart that touch.
  - **Limits:** the map is rough at curls before a bright wall, which shows as a seam with strong light, and the legs of
    small persons may be missing. Whether a child on an arm is told apart from whoever carries it was not measured.
  - **Everyone together** is one more map where at least two are kept. It adds up what the model gives to each, before
    their edges are drawn, so there is no seam between two who touch. Those it is sure of are in it as well when they
    are too small or too many to be kept as one. Photos that were looked at before there was this map are looked at again.
  - **One request for all:** `POST /api/assets/{id}/persons` answers with the map and the frame of each, and with the
    map of everyone. What is kept, who may ask and how many may wait is as for the subject, and maps go only with the
    photo, chosen or not: a photo has 11 of them at most for each picture that was looked at, of some 10 KB.
  - **Cost:** in a container with two processors a photo takes 1 to 2 s and `elea-ml` 430 MB at most; it does not begin
    with less than 600 MB free. The subject, the sky and the persons of a photo asked for at once take turns, in 11 to 17 s
    and no more memory than the subject alone.
  - `persons` of `GET /api/server` tells apps whether they can be found.
- **Finding faces:** a job looks at the 2048 px previews of photos the current model has not seen, the newest first,
  16 a run, after the search index has caught up, since `elea-ml` holds one image model at a time. Videos are left out:
  their poster frame seldom shows a face well. Every photo of a stack is looked at, but a person counts and shows a
  stack once. The detector sees a photo at 640 px, and again at 1280 px when the first look found a face below 80 px.
  Measured on 311 photos of public events from Wikimedia Commons with 1,450 faces, on four threads of a desktop
  processor: one look takes 0.15 s and finds 94 % of the faces from 40 px, both always 0.42 s and 99 %, the second
  only when needed 0.16 s in the median and 98 %. `elea-ml` takes half of the processors, at most four, and peaks at
  about 650 MB. Turned photos are upright in the preview; faces are aligned by their eyes, nose and mouth.
- **Grouping faces** works one face at a time, as photos keep arriving: density-based clustering made incremental. A
  new face joins a person, founds one with others nobody has, is suggested for one, or waits; a face that got a person
  makes the server look again at the waiting ones close to it. The comparison is brute force over int8 vectors with, for
  each person, up to 64 clear faces spread over time, so a child is known at every age. Those a user confirmed come
  first, with room for at least 16 others. The thresholds, as cosines:
  - **0.5 to join**, as the mean of the three closest faces from different moments, and **0.6 for a face that is not
    clear**. Among 93 photos of one known person each, no pair of different people reached 0.42 (highest 0.406; 0.34
    for one in a thousand), but children are more alike, and siblings most of all.
  - **0.1 closer than the next person**, else a user decides.
  - **Three moments to found a person**, so a passer-by in a row of photos stays a stranger. A moment is a minute.
  - **0.32 to suggest** a face for a person, and 0.55 between the means of two people to ask whether they are one.
  - **50 px and a clarity of 18** (the length of the embedding before it is normalised) to speak for a person. Blurred
    faces are alike whoever they show: at 40 px and 14 a quarter of the people found were made of them.

  With 0.42 to join, 84 % of those 93 photos got into a group, all of them into the right one. The others are mostly
  profiles or years apart, and wait or are suggested; with 0.5 there are more of them. In a library
  of 200,000 photos with 300,000 faces, grouping new ones takes 1.7 s and 240 MB, plus 15 ms for each face, on the
  same processor; by that, a first run needs about an hour to group all of them, beside the days of a small machine
  looking at the photos.
- **Corrections go on:** when a user says that a face is not the person, or gives it to somebody else, the server
  looks again at every face it gave that person itself. One stays while it would still join, nobody else is clearly
  closer, and it is not closer, by 0.03, to the refused faces than to those the user confirmed. Comparing with the
  confirmed ones is what finds the wrong ones, as they hold each other up. What goes joins whom it is clearly closer
  to, is suggested, or founds a person of its own; one that is still like somebody with a name is always suggested, as
  is one between two people with names. Undoing the correction brings back what went with it. Measured in a library of
  16,000 faces, with 40 faces of a child given to one much like them on purpose, those most like the wrong child: 3 to
  28 of the 40 are found without any correction, and 30 to 34 of 39 after one. After the update that brought this, all
  faces the server had given somebody are looked at once.
- **What users say** about people (names, hidden, cover, which face is whose or not whose, which two are not the same)
  is marked as theirs, lives in the database and so in every snapshot. A new model or a new rendering of a photo finds
  the faces again, matched to the known ones by where they are; what users said stays with them. Changes of people can
  be undone for 30 days, where nobody changed them again since. An admin can delete everything the models found, which
  turns faces off and keeps names and what users said; copies in old snapshots go as the snapshots do.
- **Faces marked by hand:** a user draws a frame around somebody the models missed: turned away, in sunglasses, too
  small. It is a face with a place and a person but without a vector, since the recogniser compares faces by eyes, nose
  and mouth, which such a frame may not show; so it never speaks for a person in the grouping. Its frame may be moved
  and resized, which a found face's may not. A place is in parts of the picture shown, lies within it and has sides of
  at least 0.5 %; a photo takes 100 frames, a video none, and no frame goes where a face is already (`place_taken`, as
  when two members mark the same person at once).
  - Faces are kept in parts of the file, so a frame drawn in an edited photo is mapped back through its edit: the centre
    turns with the photo and the size stays, so nothing grows or shrinks on the way there and back. In a straightened
    photo it may reach over the edge of the file and is cut there; one with less than a quarter of a side left is
    refused. A client sees only the part of a face the crop left. An edge it sends back as it got it keeps what is
    behind it, so moving another edge does not cut the face to the crop.
  - A later scan that finds the face within the frame makes the two one: the frame and what was said stay, the vector is
    new. It has to overlap by a half, or by a quarter when it is the only new face in the frame, as people draw around
    heads and the detector around faces.
  - "This is not a face" takes a statue or a pattern out of the faces and keeps its place, so neither a new scan nor a
    new model finds it there again. A drawn frame that no model found keeps nothing away.
  - Both survive like everything users said: a new model, a move to the other library and back, copies, merged
    duplicates and the deletion of what was found. Both can be undone.
  - All of it works while face recognition is off. Saying who is in a photo needs no model, no vector and no licence;
    it is a note a user writes, like a caption.
- **People API and sync:** `GET /api/people` lists the people of the libraries a user may see with a cover and a
  count, `/api/people/suggestions` what is unsure, and commands change them, so an app offline keeps them in its outbox.
  The sync carries people and the faces with a box and a person, without vectors, and tombstones for both; one
  tombstone empties the faces of a library. A client that starts to show people syncs from the start once. The
  timeline takes a person and the search up to ten, who all have to be in the photo. Album links never reach any of it.
- **Search index:** a job embeds the 512 px thumbnails of assets without an embedding of the current model, the
  newest first, 32 a run. The embeddings are stored as f16 in a table of their own, one row per asset; a row of
  another model counts as missing, so a new model indexes everything again. The server keeps an int8 copy with a
  scale per vector in memory (0.8 KB per asset, about 390 MB for 500,000) and takes in changes by sequence number. A
  search scans the copy of the libraries the user may see, with the filters applied, rescores the closest 1,000 from
  the f16 rows, drops those below a cosine of 0.05 and shows a stack by its best asset. 200,000 vectors scan in
  27 ms, and a search takes 1–2 ms once its text is embedded; the last 64 texts keep their embedding for paging.
- **Text models:** PP-OCRv6 by PaddlePaddle (Apache-2.0, code and weights): the tiny detector finds the lines and the
  small recogniser reads them, one for all languages in Latin letters, Chinese and Japanese. The three files, 23 MB, come
  unchanged from their publisher at Hugging Face, pinned by revision, size and SHA-256; `ELEA_MODELS_URL` and
  `import-models` work as for the search model. Text recognition is on by default: the download is small, the licence is
  free, nothing leaves the server, and only members of the library see the text. On 29 samples with 637 different words (receipts,
  letters, screenshots, slanted, turned and curved signs, a board in chalk, handwriting) it finds 90 % of the words.
  Bigger models of the family find no more; PP-OCRv5's for Latin letters finds 81 %. Legible handwriting comes to about
  half; old German handwriting and ornamental lettering are not read, and very long screenshots are too small in the
  preview. The recogniser knows neither the capital ẞ nor „ and ‚.
- **Reading text:** a job reads the 2048 px previews the current model has not read, the newest first, 16 a run, after
  the search index and the faces. The detector sees them at 1280 px. A line is laid flat along its middle, so curved
  ones are read, and read the other way up as well when it is doubtful. What is short and unsure is a pattern and no
  text. A photo is read for a minute at most and holds up to 400 lines and 20,000 characters; one `elea-ml` fails at twice,
  while it can read another, is left out, so none keeps the others waiting. On four threads of a desktop processor a
  photo without text takes 0.2 s and a page 0.75 s, and `elea-ml` peaks at 400 MB. From that an N100 needs 10 to 14 hours
  for 50,000 photos of which a fifth has text; this was not measured on one.
- **Stored text:** a row for each photo with its lines as JSON: text, confidence, the four corners in parts of the
  untouched file, where each word begins and ends, and whether the line stands beside the one before, such as a price. It
  goes when the photo is deleted for good, moves with it, is copied with it when a member leaves the shared library, and
  is in every snapshot; going back takes that of the snapshot, and what is missing is read again. The export leaves it
  out, since it can be made from the photo.
- **Full-text index:** SQLite's FTS5 over the words of every photo and video, one column each for the text in it, its
  caption and keywords, the names of its files and its cameras, folded by the server: case, accents and umlauts are
  gone, ß is ss, and digits are split at commas and points. A second column holds what belongs together: the groups of
  an IBAN or a phone number from each group on, words with signs in them and those broken at the end of a line. So
  `DE89370400440532013000`, `3704 0044`, `12.99`, `Kaese` and `Krankenversicherung` find what is written another way, as
  `IMG_1234`, `img1234` and `X-T5` do. Every word has to be there, wherever it is from; one of three letters or more
  also finds words that begin with it, but none is found from its middle. Triggers keep the index with the tables,
  whoever writes to them. In 200,000 photos of which a fifth has 60 words in it, texts and index take 2 KB a photo. A
  word is found in 2 ms, a camera that took all of them in 1 s, and `IMG`, with which all their names begin, in 2 s.
- **Search API:** `POST /api/search` takes the text (up to 300 characters), a scope and filters (photos or videos,
  favourites, archive, people, place, collection, stars, keywords, first and last day) and pages the results. Without a
  text it needs a filter beside scope and archive and shows what passes, the newest first, whether smart search is on or
  not; among 200,000 photos that takes half a second. `searching` in `GET /api/server` tells an app that the server knows
  stars, keywords and a search without a text, which one from before refuses. Photos with every word of a text in their
  text, caption, keywords or file name come first, the newest before the others, then those that show it, then those
  with words that only begin like it or that have some of the words only in the name of their camera, as for
  `canon wedding`; when no photo has the whole words, these lead. Those found by their camera alone are last, since it
  may have taken most of the library. For the photos found by words the answer holds up to three rows of text, each with
  where it is from and split into what was found and what stands around it, and beside them the first keyword found.
  When what photos show cannot be searched, the answer says why beside these photos; without any it is the error
  `search_disabled` while an admin has turned smart search off, which also stops downloads and indexing,
  `search_not_ready` until the model is in place or `search_unavailable` when it cannot run. `GET /api/search/progress`
  tells how many photos and videos of a scope have been looked at and in how many the text has been read, for as long as
  that goes on; a file that cannot be shown does not count. The web app says so beside the results until all but one in
  a hundred are read. While nothing is found it always does, and searches again as more is read. Album links never reach
  either. The web app searches from the header (`/` or Ctrl+K) and shows the results in the grid and viewer, with each
  filter above them as a control of its own; the desktop app sends its search to the server when signed in to one.
- **Text of a photo:** `GET /api/assets/{id}/text` answers with the lines and words at their place in the photo as edited,
  without the words the crop cut off, or in the untouched one with `original=true`, and marks the words `find` looks for as
  the search does. Only members of the library get it, `404` for everybody else. Album links and those an album is
  shared with get no text by any route: a crop may be there to hide it. Members find a photo by such words, since they
  can see the original as well.
- **Timeline:** months by local capture date, an asset without one by when it arrived. It leaves out the trash,
  the archive and assets still missing their primary resource. A stack shows as its key photo, or its earliest shown
  asset when the key is left out. In the combined view a personal asset is left out while the shared library shows
  an asset holding its primary file. The favourites outside the archive and the archive itself are views of the same
  timeline, with the same months and stacks.
  The library can also go by when assets were added, by month in UTC and the last first, to find what arrived just now.
  An import can put a whole library into one month, so the web app loads every month in parts of 2,000 assets (`offset`
  and `limit`), those in view, and lays out all of it from the bucket as ever. An index by arrival lets the server stop
  after the part. A change in the library has every loaded part read again, so parts from before and after it do not
  stay side by side. For a photo opened by its address, `GET /api/timeline/positions/{id}` tells the month and how many
  assets are listed before it.
- **Originals** are served as stored, with ranges, cached for good. Only photos, videos and audio
  keep their media type; anything else is plain bytes, and a sandboxing content security policy
  keeps a file from running as a page of the server.
- **The web app** is packed with gzip when it is built, not on every request: `<file>.gz` lies beside each file from
  2 KB on that gets smaller by it, and whoever takes gzip gets that one. The photos open with 0.7 MB that way instead of
  1.8 MB. Smaller files stay as they are, since a page of many is there sooner without unpacking each. Brotli would save
  another tenth, but browsers take it over HTTPS alone, and it would be a third copy of every file.
- **Perceptual hash:** a 64-bit DCT hash of a 32 x 32 greyscale rendering; time zones from GPS
  through an offline boundary dataset.
- **Media:** metadata is read with `exiftool -json -n -G1 -a`, and that object is the raw metadata
  kept per resource. A RAW is rendered from its largest embedded JPEG when that reaches the preview
  size, otherwise decoded: the camera's own rendering, in a fraction of the time and memory.
  It has the size its camera names for the photo (`DefaultCropSize`), as many store sensor data with a margin around it.
  Thumbhash and perceptual hash are computed from the thumbnail. A QuickTime `CreateDate`, which is
  UTC, keeps offset +00:00 when there is no position; a local time in a DST gap or fold takes the
  offset in force before the transition. Posters and transcodes tone-map HDR to SDR. Media jobs run
  (memory − 1.5 GB) / 768 MB at a time, at least one and at most one per processor.
- **Configuration:** environment variables (`ELEA_*`), listed in the README. Two directories: data
  (originals, database, snapshots) and derived files, and a third when the originals have one of their own.
- **First admin and restore:** a fresh server prints nothing secret to its log. `elea-server
  invite-admin` prints an admin invitation link, which also offers to restore a backup, and `elea-server restore
  <snapshot>` restores into an empty data directory without a browser. Both run beside the image (`docker exec` or
  `docker run`), and the web app on a fresh server points to them.
- **Web sessions** are `HttpOnly`, `Secure` behind TLS, `SameSite=Lax` cookies; state-changing
  requests authenticated by a cookie must come from the server's own origin. A session ends after
  30 days without a request. Changing the password signs out the user's other web sessions, which
  cannot be listed one by one; devices stay signed in and are revoked individually. Disabling a user
  ends all their sessions and revokes their devices.
- **Sign-in throttle:** failed attempts are counted in memory per username and per client address
  (IPv6 per /64). After five attempts for a username, or twenty from an address, each further one
  waits twice as long as the last, up to 15 minutes. Behind a reverse proxy every client shares the
  proxy's address unless the proxy is listed in `ELEA_TRUSTED_PROXIES`.
- **Client address:** the peer's address, or, when the peer is a trusted proxy, the right-most address in
  `X-Forwarded-For` that is not itself trusted (the left-most when all are). A header with an entry that is not an
  address leaves the peer's. Without trusted proxies the header is ignored, so nobody can choose their address. The
  throttles and album links use this address; the server logs none.
- **Passkeys** use `webauthn-rs`. The relying party is the host of `ELEA_PUBLIC_URL`, which must be a domain
  behind HTTPS or localhost; otherwise passkeys are off and `/api/server` says so. Registration asks for user
  verification and, where the authenticator can make one, a discoverable credential, since sign-in names no user.
  Registrations start only from a confirmed session or device (see Confirmations). Challenges are
  single-use, valid for five minutes and kept in memory (at most 10,000 sign-ins and confirmations, the oldest giving
  way, and 1,000 registrations), so a restart only drops ceremonies in progress. Sign-in counts against the password throttle,
  per address and, once the passkey is known, per username. A disabled user's passkeys stay but are refused. The
  signature counter and backup flags are stored after each sign-in; a counter that did not increase is refused and
  logged as a possibly cloned authenticator. Changing the password keeps the passkeys, and deleting one keeps the
  sessions it started.
- **OIDC** is the authorization code flow with PKCE (S256), `state` and `nonce`, hand-written on
  `jsonwebtoken`, and needs `ELEA_PUBLIC_URL`: the redirect URI is `<ELEA_PUBLIC_URL>/api/auth/oidc/callback`.
  The provider must offer the code flow, S256 and a client secret by HTTP Basic or in the form; its
  discovery document and keys are read when it is added and again after an hour. A flow is kept in
  memory for ten minutes, used once (at most 1,000, the oldest giving way) and bound to the browser by
  an `HttpOnly` cookie on the callback path holding its `state`. Only the ID token is used, no
  userinfo, and no provider token is stored. It must be signed with an asymmetric algorithm by a key
  the provider publishes; an unknown key id reads the keys once more. `iss`, `aud` (with `azp` when
  there are several audiences), `exp`, `nbf`, `iat` and `nonce` are checked with a minute of leeway.
  The callback counts against the sign-in throttle per address and answers with a redirect: to the
  page the sign-in came from with a session like a password sign-in, or back to the sign-in, account
  or invitation page with an error code. A disabled user and an unknown identity get the same answer.
  The issuer of a provider cannot change, since subjects are unique only per issuer.
- **Confirmations:** the password at `POST /api/me/confirmation`, a passkey at
  `POST /api/me/confirmation/passkey`, or a flow at a connected provider with `prompt=login` and
  `max_age=0`, confirms the session or device for five minutes, kept in memory (at most 1,000). A
  passkey confirmation allows only the user's own passkeys, needs user verification, is finished by the
  session or device that started it, counts against the sign-in throttle per address and username, and
  signs nobody in. The provider's answer must name the identity linked to the account and come back
  to the session that started it, and an `auth_time` it sends must lie within the flow. A provider
  that ignores `prompt` and `max_age` and sends no `auth_time` can confirm with a sign-in it already
  had. Registering a passkey, setting a first password, linking an identity and allowing an app need a
  confirmation. A provider flow returns to the page of the web app that started it.
- **App sign-in:** `POST /api/auth/app-sign-ins` takes a loopback redirect URI (`http://127.0.0.1` or
  `http://[::1]` with a port, no `localhost`, no query), a `state`, an S256 challenge, the device name and
  platform, and answers with the page `/app-sign-in?request=<token>`. A request lives ten minutes in memory (at
  most 1,000) under the SHA-256 of its 32-byte token. Only a web session reads, allows or cancels it, never a
  device token, and allowing needs a confirmation within the last five minutes. Allowing ends the
  request and redirects with a code of 32 random bytes that works once within a minute; cancelling redirects
  with `error=access_denied`. `POST /api/auth/device/code` exchanges code and verifier for a device like a
  password sign-in, and refuses a disabled user; a wrong verifier spends the code. Unknown requests and codes
  count against the sign-in throttle per address. No web session is created for the app.
- **Album links:** a link's token is 32 random bytes in base64url, shown once and stored as its
  SHA-256 like a device token; the page is `/s/<token>` on `ELEA_PUBLIC_URL`, else on the web app's
  own origin. Visitors use `/api/public/links/<token>/…`, where every asset is checked against the
  album. A password is an Argon2id hash under the sign-in throttle, per link and per address;
  entering it sets a 12-hour `HttpOnly`, `SameSite=Strict` cookie limited to that link's routes, and
  a new password ends it. A token that opens nothing counts against the client's address like a
  failed sign-in, so tokens cannot be tried in bulk, while visits that work count nothing. Public
  answers carry `X-Robots-Tag: noindex` and `Referrer-Policy: no-referrer`, media `Cache-Control:
  private`. A download is named after the asset id with the original's extension.
- **Guests who add** (`/api/public/links/<token>/batches`) are the only ones without an account who write to the server:
  - Every request goes through the link again, password included, and one that sends bytes asks every 5 seconds whether
    the link still takes them.
  - A file may have 4 GiB. Of undecided files the server holds 5,000 or 100 GiB per link and 20,000 or 300 GiB in all.
    An address begins 60 batches and 3,000 files an hour and sends 24 at a time, all together 64. A request that is
    silent for a minute or slower than 1 KiB/s ends. The reserve of free disk space holds as for users.
  - The first bytes decide what a file is, never its name: JPEG, PNG, WebP, HEIC, AVIF, MP4, QuickTime and 3GP. RAW and
    everything else is turned away before any program opens it.
  - The media tools open such files one at a time, as one of the media jobs, with 2 GiB of address space, a time limit
    and no core dumps, vips without the loaders it calls untrusted, and ffmpeg only with the demuxer of MP4 and a list
    of codecs. Each file gets an exiftool of its own. What exiftool finds has to agree with the first bytes, with at
    most 210 megapixels.
  - Names of guests and files lose control and invisible characters and are only text.
  - Answers do not depend on what is in the library. The id of a batch is random and works only with its link.
  - The tools are confined as for every file (see "Confined tools" in this section). Not every kernel lets that
    through, and even where it does strangers use the server's time and disk, so an admin has to turn this on, and the
    switch says whether the tools are confined here.
- **Invitations** are valid for 7 days unless the admin picks 1 hour to 30 days, and work once.
  The web app offers 1, 7 and 30 days and shows the link only once.
- **Secrets** such as Immich API keys and OIDC client secrets are encrypted with XChaCha20-Poly1305 under a server key
  kept outside the data directory when configured, else in `secret.key` beside the database,
  created with mode 0600 when the first secret is stored. The record's id is the associated data,
  so a sealed key cannot be moved to another record.
- **Outgoing requests** to addresses an admin configured, such as an Immich server or an OIDC
  provider, resolve the
  host once, refuse it when any address is link-local (cloud metadata included), multicast,
  unspecified or reserved, and connect only to the checked addresses, so a second lookup cannot
  point elsewhere. Private and loopback addresses are allowed, since a household's Immich runs
  there. Plain HTTP only on the local network, no proxy, no redirects to another origin. An
  original from Immich may be up to 64 GiB.
- **Shared crates:** `crates/media` (`elea-media`, GPL-3.0) wraps the media tools and parses
  metadata, so a client can reuse it. `crates/immich` (`elea-immich`, GPL-3.0) is the read-only
  Immich client carried over from the desktop app.
- **OpenAPI:** generated from the Rust types with `utoipa`, served at `/api/openapi.json` and
  checked into `crates/protocol/openapi.json`; a test fails when the copy is stale. Every operation
  has its own id. The web app generates its TypeScript types from it (checked in, lint fails when
  stale) and does not decode answers at run time, since the server serves the app built from the
  same document.
- **Web app:** shadcn/ui on Base UI with its own tokens: neutral greys that never tint a photo,
  one blue accent, Fira Sans bundled. Theme (system, light, dark) and language are kept per browser,
  not per account, and can be changed before sign-in too. A route guard asks `/api/me`, sends a
  visitor without a session to sign-in and back to the page they wanted; a request that finds the
  session gone does the same.
- **Browser uploads:** three files at a time over XHR, the only browser API that reports upload
  progress. Files up to 64 MiB are hashed first, asked about with the upload check and sent in one
  request; larger ones skip the hash and go as a resumable upload in 16 MiB parts that survives a
  lost connection or a server restart.
- **Android store:** `apps/android/store` mirrors the library as the desktop does (see [Desktop
  app](desktop.md#sync)), in a database of its own per user, so nobody sees what another one had; signing out deletes
  it, being signed out by the server does not. It is plain SQL through the SQLite that `androidx.sqlite` bundles: a
  timeline of 100,000 assets is read into packed arrays, where Room would make an object per row, and the same SQLite
  runs in the tests and on every Android version. Assets have a key of the store's own, not only the server's id, so
  that photos that are only on the phone can join the timeline: the phone's files have keys below zero, and an asset
  that arrives with the content of one takes its key over. The app asks the media store what changed since its last
  look by its generation numbers, before Android 11 by going through all of it.
- **Android timeline and viewer:** one Compose canvas draws the grid, with the web's layout and a scroll and zoom
  state of its own: a dense level shows hundreds of tiles, too many for a node each. TalkBack gets nodes for the
  tiles on screen while it runs. Images are loaded by little code of our own instead of an image library, because the
  order matters: what is on screen first, files on the phone apart from requests, and nothing for photos that fly
  past. The viewer decodes the original once the preview's pixels run out, up to 100 MB in memory, beyond which it is
  sampled down. Video plays through Media3 with the device token, from the light version, and what the first answer
  gave stays the file of that player, as on the desktop; it begins with half a second in hand. The still stays until
  the first frame is drawn. When the phone fails to decode what it said it could, the app asks once more for H.264 and
  AAC. A photo with motion plays it while a finger holds it, and once from
  its badge or TalkBack's actions; nothing plays by itself. The motion fades in over the still, which stays where it
  is, and has no sound, since a finger on a photo must not stop the music. A clip inside a file of the phone is read in
  place. To share an original of the server it is first saved whole to a
  folder in the cache that is emptied after a day; a file of the phone is shared as it is.
- **Android stacks:** the store works out while it reads which photo a stack shows as, by the rule of the server and
  with the key photo picked on the phone, so stacks, month counts, places and memories are right offline. A move that
  still waits takes photos out of their stack at once: each library has its own stack of a burst. A swipe in the viewer
  goes from stack to stack, a strip above the actions through the photos of one. The photo on screen stays when the
  stack gets another key photo; when it goes away, the next one of its stack takes its place.
- **Android captions, RAW and trash:** a caption, the file a pair shows and a key photo wait in the queue and are laid
  over the assets when they are read. How many days the trash keeps things comes with every page of the sync.
- **Android albums beyond the sync:** what the server tells of shared and smart albums is in tables of its own, one row
  per entry, so a sync from the start leaves it alone and a photo of somebody else never is an asset. A row of a photo
  that is in the user's libraries only refers to it. Others get keys from 2^62 on, which no function for assets
  finds. Their pictures are in a directory apart from those of the libraries. An album is read in pages; an entry that
  was not in any of them goes once the last has arrived, so an attempt that breaks off removes nothing.
- **Android collections:** the store keeps what an asset is as bits, null for one that came from a server that did not
  tell. While there is such a row, the app asks the server after a sync whether it tells them and then begins a sync
  from the start. All collections are counted in one pass, which takes about 0.7 s for 200,000 assets in an emulator,
  where one timeline each takes two to three times as long; the last result shows until the next one is there.
- **Android corrections:** a correction waits in the queue with its parameters, and the queue is folded over the values
  of the server in order. The values shown are written into the assets, with those of the server beside them, so
  reading the timeline costs no more than without corrections. The undo of a change the server took keeps the value
  from before until the server has answered, unless the asset was corrected again. The offset of a photo is chosen
  among those in use, named by their zones at that time of the year.
- **Android contents:** what a photo shows is part of the same bits, with those of the server beside them and the queued
  corrections folded over. The update that brought them begins a sync from the start, whatever the server is: only it
  knows which photos were looked at before.
- **Android frames of faces:** the place shown is written into the face, with the server's beside it, as with corrections.
  A place counts only as long as the photo is turned and cropped as it was then, whatever becomes of its light: after
  that the queued frame is no longer laid over it, and the server refuses it. The tags are laid out in the layout phase
  from where the photo is, so they follow a zoom without composing anew.
- **Android edits:** a queued edit keeps the settings each photo has after it, with those the app does not know as they
  came. Where the server's picture is not the one wanted, the app works out the size, sets the server's size, hash and
  motion aside and marks the photo as drawn by the phone; the files are made when somebody looks at them, under a
  version of their own in the cache of images. The geometry in `core` runs against the same `edit-cases.json` as the
  server and the web, and what draws is one matrix for the editor and for the files.
- **Android albums:** changes to albums wait in the same queue as those to photos, sent in order, each under the id
  it was given on the phone. As the client gives an album its id, one made offline can be filled, renamed and deleted
  before the server knows it. The queue is laid over the albums when they are read, not written into them, so a
  refusal takes back only its own change; when the server refuses an album, what was queued for it goes with it, told
  once. Photos the server does not take into an album are left out and the rest is sent again. Links are made, listed
  and revoked online only, and the address of a new one is never written to the store.
- **Photos that are gone** or in the trash do not keep a change from the others: every client sends it again without
  those `assets_not_found` and `asset_trashed` name and says how many stayed as they were. To trash or delete what is
  gone already is done, without a word. Any other refusal is of the whole change.
- **Android shared library:** moving photos waits in the queue like every other change, so it shows at once and works
  offline. A move is all or none on the server, so one of what someone else added is undone as a whole. The store
  refuses what cannot work right away: moving back what someone else added, or anything in the trash. Creating,
  inviting, joining, leaving and the contribution rules need the server and say so while it cannot be reached.
  Invitations and notices live in memory only: they are fetched before the sync and shown after it, so a notice never
  points at photos the store does not have yet, and an answer asked for before the user changed something is dropped.
  Both count on the badge of the Library tab.
- **Android search:** the server searches; the app maps its ids to the assets of the store and shows them in the
  grid of the timeline, in the order of the server and without months. What the store does not have yet is counted
  above them and asks for a sync. The pages go by offset, so each begins with the last result of the one before: when
  another stands there, the library changed meanwhile and the app asks again from the start. The last 20 texts are
  kept in the store and go with it.
  Without a text the store answers by the filters alone, offline as well; `search-cases.json` and `label-cases.json`
  beside the protocol test it against the server. The app offers these two once the server says that it knows them
  (`searching`), so that a filter does not have to go when somebody adds a text. Beside a text what the user changed
  since the answer leaves the results, as with the other filters.
- **Android lock:** the question is Android's own `BiometricPrompt`, which our oldest version has, with the screen lock
  as the other way in; `androidx.biometric` would add a fragment for versions we do not support. On Android 10 that
  question reports a cancellation as soon as the user goes on to the PIN and nothing afterwards, so there the app asks
  with Android's older page for the screen lock, which takes the finger as well. It lies over the app, so leaving for up
  to five seconds while a question is up is not being away, nor is a turn of the screen. The pages leave the composition
  while it is locked and keep their state the way they do when the phone turns.
- **Android notification of memories:** off until the user turns it on. The phone finds the memories of the day in its
  store at the chosen time and asks nobody but, for five seconds, its own server for changes and the picture. It is an
  inexact alarm, which needs no permission, works in Doze and comes within the hour. The day counts as told before
  anything is looked up, and the last seven such days are kept, so neither a reboot nor a clock or time zone that is
  changed brings one twice; a day whose memories were opened in the app is silent. A locked screen shows it without
  photo and year where the user hides sensitive content. Signing out turns it off.
- **Android widget:** shows the memories of the day in turn, without any a favourite, another one each day, or else the
  latest photo. It is drawn anew when the day changes and when what it shows changed in the store; it does not poll, and
  nothing wakes the phone for it. It has at most six years, and all of its pictures together take two thirds of what
  Android allows a widget, so on a large one they are smaller. The latest year alone stays where the user removed
  animations or uses TalkBack. Signed out it says so without any picture. It is made of `RemoteViews`: Glance would
  bring WorkManager and DataStore along for two small layouts and has nothing that shows views in turn.
- **Android map:** the places come from the store, so the list works offline. The map is drawn by little code of our
  own: projection, gestures and markers around the image loader of the timeline, which gets the tiles from the server
  with the device token. A library would earn too little: the server draws the map already, MapLibre would add a native
  renderer of many megabytes, osmdroid is archived. Tiles are kept in the media cache and count towards its limit; after
  a day the app asks the server again and shows the old one while it cannot be reached. It asks for them light or dark
  and with German or English names, as the interface is, and at twice the scale, since the screens of phones are dense.
  The credits are a menu, whose rows are easier to hit than links in a text. Once the user moves the map, its names go
  and the (i) that opens them stays, as the attribution guidelines of OpenStreetMap allow.

## Layout

| Path | Content |
|---|---|
| `crates/protocol` | `elea-protocol`: API and sync types shared by the server and the Rust clients |
| `crates/server` | `elea-server`: HTTP, store, storage, uploads, sync, jobs, imports |
| `crates/map` | `elea-map`: draws the tiles of the map from vector tiles |
| `crates/color` | `elea-color`: what light and colour settings do to a pixel, looks and tables |
| `crates/detail` | `elea-detail`: takes noise out of photos and sharpens them |
| `crates/ml` | `elea-ml`: runs the models of search, faces and text on ONNX Runtime in a process beside the server |
| `crates/ml-protocol` | `elea-ml-protocol`: the messages between the server and `elea-ml` |
| `crates/media` | `elea-media`: metadata, thumbnails and video through the media tools |
| `crates/immich` | `elea-immich`: read-only Immich API client |
| `crates/editing` | `elea-editing`: editing a photo without a store or a network, for every client in Rust |
| `crates/code-text` | `elea-code-text`: what the text of a QR code says and where it leads, for every client in Rust |
| `crates/library` | `elea-library`: the desktop app's local library (store, sync, media cache, changes, search) |
| `crates/bridge` | `elea-bridge`: C++ bindings of the local library for the desktop app (`cxx`) |
| `crates/android` | `elea-android`: what the Android app has Rust compute (JNI) |
| `apps/web` | Web app |
| `apps/linux` | Desktop app: Qt Quick and C++ on `crates/library` |
| `apps/android` | Android app: Kotlin and Compose |

`crates/server`, and `crates/map`, `crates/ml` and `crates/ml-protocol`, which only the server runs, are AGPL-3.0. The other
crates stay GPL-3.0 like the clients, so linking them does not put the clients under the AGPL.

## Stages

1. **Core** (done): users with invitations and passwords, devices, libraries and contribution rules,
   uploads, storage, metadata, thumbnails, sync, snapshots, restore and export, the nightly Immich
   import, the Docker image, and the desktop client on the new server. The Immich mobile apps keep
   backing up during this stage and the import carries their uploads across.
2. **Web app** (done): browsing and managing the library in the browser, album links for people without an
   account, passkeys, OIDC and the import from Google Photos and folders.
3. **Mobile apps:** iOS and Android, gallery and background upload (see Clients). From here on Immich is no
   longer needed for backups.
4. **Search and faces:** smart search with SigLIP 2 through ONNX Runtime, and places from an offline geocoding
   dataset, are done, as are memories in the web app, on Android and on the desktop. So are faces on the server and
   people in the web app, on Android and on the desktop, off unless an admin turns them on, and names on the photo in
   the web app, on Android and on the desktop. Text in photos is read on the server and shown in the web app, on
   Android and on the desktop. Faces in videos follow.
5. **Editing:** crop, light, colour, looks, presets and the history are done on the server, in the web app, on the
   desktop and on Android (see Editing).
