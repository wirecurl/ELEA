-- Ids are UUIDv7 as text, times are Unix seconds (UTC).

-- Every row a client mirrors carries `seq`, the value of this counter at its last change.
CREATE TABLE sequence (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    value INTEGER NOT NULL
) STRICT;
INSERT INTO sequence (id, value) VALUES (1, 0);

CREATE TABLE users (
    id TEXT PRIMARY KEY,
    username TEXT NOT NULL COLLATE NOCASE UNIQUE,
    name TEXT NOT NULL,
    password_hash TEXT NOT NULL,
    is_admin INTEGER NOT NULL CHECK (is_admin IN (0, 1)),
    disabled_at INTEGER,
    created_at INTEGER NOT NULL,
    seq INTEGER NOT NULL
) STRICT;

-- A personal library has an owner and no name (clients show a translated one); the shared library has a name.
CREATE TABLE libraries (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL CHECK (kind IN ('personal', 'shared')),
    owner_id TEXT REFERENCES users (id),
    name TEXT,
    created_at INTEGER NOT NULL,
    seq INTEGER NOT NULL,
    CHECK (
        (kind = 'personal' AND owner_id IS NOT NULL AND name IS NULL)
        OR (kind = 'shared' AND owner_id IS NULL AND name IS NOT NULL)
    )
) STRICT;
CREATE UNIQUE INDEX libraries_one_personal_per_owner ON libraries (owner_id) WHERE kind = 'personal';
CREATE UNIQUE INDEX libraries_one_shared ON libraries (kind) WHERE kind = 'shared';

-- The owner of a personal library is its only member, so access to any library is one lookup here.
CREATE TABLE library_members (
    library_id TEXT NOT NULL REFERENCES libraries (id),
    user_id TEXT NOT NULL REFERENCES users (id),
    created_at INTEGER NOT NULL,
    seq INTEGER NOT NULL,
    PRIMARY KEY (library_id, user_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX library_members_user ON library_members (user_id);

CREATE TABLE invitations (
    id TEXT PRIMARY KEY,
    token_hash BLOB NOT NULL UNIQUE,
    is_admin INTEGER NOT NULL CHECK (is_admin IN (0, 1)),
    created_by TEXT REFERENCES users (id),
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    used_at INTEGER,
    used_by TEXT REFERENCES users (id),
    CHECK ((used_at IS NULL) = (used_by IS NULL))
) STRICT;

CREATE TABLE sessions (
    id TEXT PRIMARY KEY,
    token_hash BLOB NOT NULL UNIQUE,
    user_id TEXT NOT NULL REFERENCES users (id),
    created_at INTEGER NOT NULL,
    last_used_at INTEGER NOT NULL,
    user_agent TEXT
) STRICT;
CREATE INDEX sessions_user ON sessions (user_id);

CREATE TABLE devices (
    id TEXT PRIMARY KEY,
    token_hash BLOB NOT NULL UNIQUE,
    user_id TEXT NOT NULL REFERENCES users (id),
    name TEXT NOT NULL,
    platform TEXT NOT NULL CHECK (platform IN ('ios', 'android', 'macos', 'windows', 'linux')),
    created_at INTEGER NOT NULL,
    last_seen_at INTEGER NOT NULL,
    revoked_at INTEGER
) STRICT;
CREATE INDEX devices_user ON devices (user_id);

CREATE TABLE settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    snapshots_enabled INTEGER NOT NULL DEFAULT 1 CHECK (snapshots_enabled IN (0, 1)),
    trash_days INTEGER NOT NULL DEFAULT 30 CHECK (trash_days BETWEEN 1 AND 365)
) STRICT;
INSERT INTO settings (id) VALUES (1);
