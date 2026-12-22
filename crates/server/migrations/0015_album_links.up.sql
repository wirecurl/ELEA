-- Links that show an album to people without an account. Like device tokens, only the SHA-256 of a link's token is
-- stored; its password is an Argon2id hash. Revoking a link deletes it.
CREATE TABLE album_links (
    id TEXT PRIMARY KEY,
    album_id TEXT NOT NULL REFERENCES albums (id) ON DELETE CASCADE,
    token_hash BLOB NOT NULL UNIQUE,
    label TEXT,
    password_hash TEXT,
    allow_downloads INTEGER NOT NULL CHECK (allow_downloads IN (0, 1)),
    expires_at INTEGER,
    created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX album_links_album ON album_links (album_id);

-- Visitors who entered a link's password, by the SHA-256 of the token in their cookie.
CREATE TABLE album_link_grants (
    token_hash BLOB PRIMARY KEY,
    link_id TEXT NOT NULL REFERENCES album_links (id) ON DELETE CASCADE,
    expires_at INTEGER NOT NULL
) STRICT;
CREATE INDEX album_link_grants_link ON album_link_grants (link_id);

-- When the user's album links last changed, so their other clients hear of it.
ALTER TABLE users ADD COLUMN album_links_seq INTEGER NOT NULL DEFAULT 0;
