-- Whether links may let guests add photos at all, which exposes the media tools to files of strangers.
ALTER TABLE settings ADD COLUMN guests_may_add INTEGER NOT NULL DEFAULT 0 CHECK (guests_may_add IN (0, 1));

-- What a link is for: looking at the album, also adding to it, or only adding without seeing anything of it.
ALTER TABLE album_links ADD COLUMN access TEXT NOT NULL DEFAULT 'view'
    CHECK (access IN ('view', 'view_and_add', 'add'));

-- The name a guest gave who sent the photo, for an asset that was taken in from one.
ALTER TABLE assets ADD COLUMN guest_name TEXT;

-- What one guest sends through a link in one go. It belongs to the owner of the album, who decides about it also after
-- the link or the album is gone. The id is random, since a guest shows with it that a file is theirs.
CREATE TABLE guest_batches (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users (id),
    link_id TEXT REFERENCES album_links (id) ON DELETE SET NULL,
    album_id TEXT REFERENCES albums (id) ON DELETE SET NULL,
    -- As the link was called when the guest came.
    link_label TEXT,
    guest_name TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    -- From when on the time runs after which undecided files go: the last file or the last undo.
    counted_from INTEGER NOT NULL,
    -- When the owner was told that this time is running out.
    warned_at INTEGER
) STRICT;
CREATE INDEX guest_batches_user ON guest_batches (user_id);
CREATE INDEX guest_batches_link ON guest_batches (link_id);
CREATE INDEX guest_batches_album ON guest_batches (album_id);

-- The files of guests, apart from `assets` so that no query of the library can meet them. Their bytes are in
-- `guests/<id>` beside the originals. A file is `arriving`, then `arrived` until the server has looked into it, then
-- `ready` or `unreadable`. One `taken` or `deleted` is only kept for a while, so that a guest who asks learns nothing
-- of what became of it.
CREATE TABLE guest_files (
    id TEXT PRIMARY KEY,
    batch_id TEXT NOT NULL REFERENCES guest_batches (id) ON DELETE CASCADE,
    state TEXT NOT NULL CHECK (state IN ('arriving', 'arrived', 'ready', 'unreadable', 'taken', 'deleted')),
    filename TEXT NOT NULL,
    -- When the file was last changed, as the guest's browser says.
    modified_at INTEGER,
    -- As announced, which the limits count.
    length INTEGER NOT NULL CHECK (length > 0),
    received INTEGER NOT NULL DEFAULT 0 CHECK (received BETWEEN 0 AND length),
    created_at INTEGER NOT NULL,
    changed_at INTEGER NOT NULL,
    completed_at INTEGER,
    -- When the owner refused it; it can be taken back until the file is deleted.
    refused_at INTEGER,
    -- How often the server began to look into it: a file that brings it down is not tried for ever.
    looks INTEGER NOT NULL DEFAULT 0,
    -- What it found.
    kind TEXT CHECK (kind IN ('image', 'video')),
    sha256 TEXT,
    metadata TEXT,
    mime_type TEXT,
    width INTEGER,
    height INTEGER,
    duration_ms INTEGER,
    -- The wall clock where it was taken, in seconds as if it were UTC.
    captured_local INTEGER,
    thumbhash BLOB,
    -- A photo of the owner's that looks the same.
    similar_asset_id TEXT REFERENCES assets (id) ON DELETE SET NULL,
    CHECK ((state = 'arriving') = (completed_at IS NULL)),
    CHECK (state <> 'ready' OR kind IS NOT NULL AND sha256 IS NOT NULL AND metadata IS NOT NULL)
) STRICT;
CREATE INDEX guest_files_batch ON guest_files (batch_id);
CREATE INDEX guest_files_state ON guest_files (state);
CREATE INDEX guest_files_similar ON guest_files (similar_asset_id);

-- Notices about files of guests, one per link and burst: that some `arrived`, or that undecided ones are `expiring`.
CREATE TABLE guest_notices (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users (id),
    kind TEXT NOT NULL CHECK (kind IN ('arrived', 'expiring')),
    link_id TEXT REFERENCES album_links (id) ON DELETE SET NULL,
    album_id TEXT REFERENCES albums (id) ON DELETE SET NULL,
    count INTEGER NOT NULL CHECK (count > 0),
    -- The guest who sent the last file, and whether others sent some too.
    guest_name TEXT NOT NULL,
    others INTEGER NOT NULL CHECK (others IN (0, 1)),
    -- When the first undecided file goes.
    expires_at INTEGER,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    seen_at INTEGER,
    CHECK ((kind = 'expiring') = (expires_at IS NOT NULL))
) STRICT;
CREATE INDEX guest_notices_user ON guest_notices (user_id);
CREATE INDEX guest_notices_link ON guest_notices (link_id);
CREATE INDEX guest_notices_album ON guest_notices (album_id);

-- When the files that guests sent the user last changed, so their clients hear of it.
ALTER TABLE users ADD COLUMN guest_files_seq INTEGER NOT NULL DEFAULT 0;
