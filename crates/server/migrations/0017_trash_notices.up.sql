-- Contributors are told when other members put assets they contributed to the shared library in the trash. Such
-- assets join the contributor's notice that is not seen yet, or start one. Restoring takes an asset out, and a notice
-- left empty goes; purging keeps the entry without its asset, so the notice still tells of it.
CREATE TABLE trash_notices (
    id TEXT PRIMARY KEY,
    library_id TEXT NOT NULL REFERENCES libraries (id),
    user_id TEXT NOT NULL REFERENCES users (id),
    updated_at INTEGER NOT NULL,
    seen_at INTEGER
) STRICT;
CREATE INDEX trash_notices_user ON trash_notices (user_id, updated_at);
CREATE UNIQUE INDEX trash_notices_unseen ON trash_notices (user_id, library_id) WHERE seen_at IS NULL;

CREATE TABLE trash_notice_assets (
    notice_id TEXT NOT NULL REFERENCES trash_notices (id) ON DELETE CASCADE,
    asset_id TEXT UNIQUE REFERENCES assets (id),
    trashed_by TEXT NOT NULL REFERENCES users (id),
    trashed_at INTEGER NOT NULL
) STRICT;
CREATE INDEX trash_notice_assets_notice ON trash_notice_assets (notice_id, trashed_at);

-- When the user's notices last changed, so their clients hear of it.
ALTER TABLE users ADD COLUMN notices_seq INTEGER NOT NULL DEFAULT 0;
