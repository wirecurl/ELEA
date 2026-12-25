-- What an asset is besides its columns, to list all of a kind without going through the library: a selfie, panorama or
-- screenshot by what its files say, with a RAW, or moving as a Live Photo does unless it is edited. `taken_over` marks the
-- copy of an asset somebody else contributed. A table of its own, as a new column of `assets` or `resources` would have
-- SQLite check all their rows.
CREATE TABLE asset_traits (
    trait TEXT NOT NULL
        CHECK (trait IN ('selfie', 'panorama', 'screenshot', 'raw', 'live', 'taken_over')),
    asset_id TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    PRIMARY KEY (trait, asset_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX asset_traits_asset ON asset_traits (asset_id);

-- The assets from before that nobody looked at yet, and how often a file of theirs could not be read.
CREATE TABLE asset_traits_pending (
    asset_id TEXT PRIMARY KEY REFERENCES assets (id) ON DELETE CASCADE,
    attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0)
) STRICT, WITHOUT ROWID;
INSERT INTO asset_traits_pending (asset_id) SELECT id FROM assets;
CREATE INDEX asset_traits_pending_next ON asset_traits_pending (attempts, asset_id DESC);
