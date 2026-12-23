-- Users somebody shares an album with: a viewer looks, a contributor also adds photos and takes out their own. The
-- notice that tells them about it goes once it was seen for a while, and with the membership.
CREATE TABLE album_members (
    album_id TEXT NOT NULL REFERENCES albums (id) ON DELETE CASCADE,
    user_id TEXT NOT NULL REFERENCES users (id),
    role TEXT NOT NULL CHECK (role IN ('viewer', 'contributor')),
    added_at INTEGER NOT NULL,
    notice_id TEXT UNIQUE,
    notice_seen_at INTEGER,
    PRIMARY KEY (album_id, user_id),
    CHECK (notice_id IS NOT NULL OR notice_seen_at IS NULL)
) STRICT, WITHOUT ROWID;
CREATE INDEX album_members_user ON album_members (user_id);

-- Whether members may download the originals.
ALTER TABLE albums ADD COLUMN allow_downloads INTEGER NOT NULL DEFAULT 0 CHECK (allow_downloads IN (0, 1));

-- Who added an entry vouches for it: the album's other users see the asset while they do. `downloads` is 0 when
-- downloads were off as a member added it, who then never agreed to give the original away.
CREATE TEMP TABLE kept_entries AS
    SELECT e.album_id, e.asset_id, e.added_at, al.user_id AS added_by, e.seq
    FROM album_assets e JOIN albums al ON al.id = e.album_id;
DROP TABLE album_assets;
CREATE TABLE album_assets (
    album_id TEXT NOT NULL REFERENCES albums (id),
    asset_id TEXT NOT NULL REFERENCES assets (id),
    added_at INTEGER NOT NULL,
    added_by TEXT NOT NULL REFERENCES users (id),
    downloads INTEGER NOT NULL CHECK (downloads IN (0, 1)),
    seq INTEGER NOT NULL,
    PRIMARY KEY (album_id, asset_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX album_assets_asset ON album_assets (asset_id);
CREATE INDEX album_assets_added_by ON album_assets (added_by, album_id);
-- For the cover, the newest of an album.
CREATE INDEX album_assets_added_at ON album_assets (album_id, added_at, asset_id);
INSERT INTO album_assets (album_id, asset_id, added_at, added_by, downloads, seq)
    SELECT album_id, asset_id, added_at, added_by, 1, seq FROM kept_entries;
DROP TABLE kept_entries;

-- The entries a command that adds to or removes from an album replaced, to undo it while the command is kept. Without
-- `added_by` there was none. `seq` is the command's, which an entry it made has.
CREATE TABLE replaced_album_entries (
    command_id TEXT NOT NULL REFERENCES commands (id) ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED,
    album_id TEXT NOT NULL REFERENCES albums (id) ON DELETE CASCADE,
    asset_id TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    added_at INTEGER,
    added_by TEXT REFERENCES users (id),
    downloads INTEGER CHECK (downloads IN (0, 1)),
    PRIMARY KEY (command_id, asset_id),
    CHECK ((added_by IS NULL) = (added_at IS NULL) AND (added_by IS NULL) = (downloads IS NULL))
) STRICT, WITHOUT ROWID;
CREATE INDEX replaced_album_entries_album ON replaced_album_entries (album_id);
CREATE INDEX replaced_album_entries_asset ON replaced_album_entries (asset_id);

-- When something about an album the user shares or is a member of last changed, so their clients hear of it.
ALTER TABLE users ADD COLUMN shared_albums_seq INTEGER NOT NULL DEFAULT 0;
