-- What the duplicate finder looked at: an asset counts as checked while its perceptual hash and library are still
-- the ones recorded here. No foreign key on the library, which may be gone by then.
CREATE TABLE duplicate_checks (
    asset_id TEXT PRIMARY KEY REFERENCES assets (id),
    phash INTEGER NOT NULL,
    library_id TEXT NOT NULL,
    checked_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

-- Suggested duplicates. `similar` groups the same photo in different files of one library; `personal_copy` a
-- personal asset with the assets of the shared library that hold its primary file, in the personal library.
-- Resolved groups are kept, so their assets are not suggested together again.
CREATE TABLE duplicate_groups (
    id TEXT PRIMARY KEY,
    library_id TEXT NOT NULL REFERENCES libraries (id),
    kind TEXT NOT NULL CHECK (kind IN ('similar', 'personal_copy')),
    status TEXT NOT NULL CHECK (status IN ('open', 'dismissed', 'merged')),
    resolved_by TEXT REFERENCES users (id),
    resolved_at INTEGER,
    created_at INTEGER NOT NULL,
    CHECK ((status = 'open') = (resolved_at IS NULL)),
    CHECK ((status = 'open') = (resolved_by IS NULL))
) STRICT;
CREATE INDEX duplicate_groups_library ON duplicate_groups (library_id, status);

CREATE TABLE duplicate_members (
    group_id TEXT NOT NULL REFERENCES duplicate_groups (id),
    asset_id TEXT NOT NULL REFERENCES assets (id),
    PRIMARY KEY (group_id, asset_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX duplicate_members_asset ON duplicate_members (asset_id);

-- What merging duplicates took over from another asset: its location, and its capture time, which a refresh from the
-- resources then leaves alone.
ALTER TABLE assets ADD COLUMN latitude REAL CHECK (latitude BETWEEN -90 AND 90);
ALTER TABLE assets ADD COLUMN longitude REAL CHECK (longitude BETWEEN -180 AND 180);
ALTER TABLE assets ADD COLUMN altitude REAL;
ALTER TABLE assets ADD COLUMN capture_fixed INTEGER NOT NULL DEFAULT 0 CHECK (capture_fixed IN (0, 1));
