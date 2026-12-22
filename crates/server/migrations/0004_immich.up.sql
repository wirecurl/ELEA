-- Immich accounts whose assets are imported into the personal library of `user_id`, at most one per user. The API
-- key is sealed with the server's secret key, the source id as associated data. The counts describe the last run.
CREATE TABLE immich_sources (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL UNIQUE REFERENCES users (id),
    base_url TEXT NOT NULL,
    api_key BLOB NOT NULL,
    immich_user_id TEXT NOT NULL,
    immich_user_name TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    run_started_at INTEGER,
    run_finished_at INTEGER,
    imported INTEGER NOT NULL DEFAULT 0 CHECK (imported >= 0),
    skipped INTEGER NOT NULL DEFAULT 0 CHECK (skipped >= 0),
    failed INTEGER NOT NULL DEFAULT 0 CHECK (failed >= 0),
    last_error TEXT
) STRICT;

-- What the import knows about an asset of a source: the Immich checksum of the file and the Live Photo video it
-- imported, the asset's fields in Immich at the last run, and why the last attempt failed. A row outlives the Elea
-- asset, so an asset deleted in Elea is not imported again while its file stays the same.
CREATE TABLE immich_assets (
    source_id TEXT NOT NULL REFERENCES immich_sources (id),
    immich_id TEXT NOT NULL,
    checksum TEXT,
    live_video_id TEXT,
    favourite INTEGER NOT NULL CHECK (favourite IN (0, 1)),
    archived INTEGER NOT NULL CHECK (archived IN (0, 1)),
    caption TEXT,
    error TEXT,
    PRIMARY KEY (source_id, immich_id)
) STRICT, WITHOUT ROWID;

-- The fields of an asset as the import of a source last set them. It changes a field only while the asset still has
-- that value, so a change made in Elea is never overwritten.
CREATE TABLE immich_applied (
    source_id TEXT NOT NULL REFERENCES immich_sources (id),
    asset_id TEXT NOT NULL REFERENCES assets (id),
    favourite INTEGER NOT NULL CHECK (favourite IN (0, 1)),
    archived INTEGER NOT NULL CHECK (archived IN (0, 1)),
    caption TEXT,
    PRIMARY KEY (source_id, asset_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX immich_applied_asset ON immich_applied (asset_id);
