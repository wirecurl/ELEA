-- Commands clients sent, by the id the client made, so a retry is applied once. Only applied commands are kept;
-- `payload_sha256` tells a retry from another command under the same id. Pruned after 30 days.
CREATE TABLE commands (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users (id),
    kind TEXT NOT NULL,
    payload_sha256 TEXT NOT NULL,
    result TEXT NOT NULL,
    applied_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE INDEX commands_applied ON commands (applied_at);

-- A user's albums; they hold any asset the user can see.
CREATE TABLE albums (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users (id),
    name TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    seq INTEGER NOT NULL
) STRICT;
CREATE INDEX albums_user ON albums (user_id);

CREATE TABLE album_assets (
    album_id TEXT NOT NULL REFERENCES albums (id),
    asset_id TEXT NOT NULL REFERENCES assets (id),
    added_at INTEGER NOT NULL,
    seq INTEGER NOT NULL,
    PRIMARY KEY (album_id, asset_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX album_assets_asset ON album_assets (asset_id);

-- More of what disappears, for the tombstones of sync: deleted albums, assets taken out of an album, deleted stacks.
CREATE TABLE album_deletions (
    album_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX album_deletions_seq ON album_deletions (seq);

CREATE TABLE album_departures (
    album_id TEXT NOT NULL,
    asset_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX album_departures_seq ON album_departures (seq);

CREATE TABLE stack_deletions (
    stack_id TEXT NOT NULL,
    library_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX stack_deletions_seq ON stack_deletions (seq);

-- Tombstones up to this sequence number were pruned, so a sync cursor before it cannot continue.
CREATE TABLE sync_horizon (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    seq INTEGER NOT NULL
) STRICT;
INSERT INTO sync_horizon (id, seq) VALUES (1, 0);

-- Files to remove once the rows that needed them are deleted: an original whose blob no resource refers to any more,
-- the derived files of a deleted asset. A job removes them; an original whose blob was stored again is kept.
CREATE TABLE file_removals (
    kind TEXT NOT NULL CHECK (kind IN ('original', 'derived')),
    key TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (kind, key)
) STRICT, WITHOUT ROWID;

CREATE INDEX assets_library_seq ON assets (library_id, seq, id);
CREATE INDEX assets_trashed ON assets (trashed_at) WHERE trashed_at IS NOT NULL;
