-- Contributors are told when another member puts assets they contributed to the shared library in the trash: one
-- notice per contributor and command. Its assets are those still in the trash from it; restoring one removes it from
-- the notice and counts it as restored, purging one removes it.
CREATE TABLE trash_notices (
    id TEXT PRIMARY KEY,
    library_id TEXT NOT NULL REFERENCES libraries (id),
    user_id TEXT NOT NULL REFERENCES users (id),
    trashed_by TEXT NOT NULL REFERENCES users (id),
    asset_count INTEGER NOT NULL CHECK (asset_count > 0),
    restored_count INTEGER NOT NULL DEFAULT 0 CHECK (restored_count BETWEEN 0 AND asset_count),
    created_at INTEGER NOT NULL,
    seen_at INTEGER,
    CHECK (user_id <> trashed_by)
) STRICT;
CREATE INDEX trash_notices_user ON trash_notices (user_id, created_at);

CREATE TABLE trash_notice_assets (
    notice_id TEXT NOT NULL REFERENCES trash_notices (id) ON DELETE CASCADE,
    asset_id TEXT NOT NULL REFERENCES assets (id),
    PRIMARY KEY (notice_id, asset_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX trash_notice_assets_asset ON trash_notice_assets (asset_id);

-- When the user's notices last changed, so their clients hear of it.
ALTER TABLE users ADD COLUMN notices_seq INTEGER NOT NULL DEFAULT 0;
