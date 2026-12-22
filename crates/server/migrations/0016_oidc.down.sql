-- Refuses while an account has no password, rather than leaving it without a way to sign in or losing it: each such
-- account sets a password first. SQLite names a failed CHECK constraint in its error, so the name says why.
CREATE TEMP TABLE accounts_without_a_password (
    count INTEGER NOT NULL
        CONSTRAINT "some accounts have no password; each must set one before this downgrade" CHECK (count = 0)
) STRICT;
INSERT INTO accounts_without_a_password SELECT count(*) FROM users WHERE password_hash IS NULL;
DROP TABLE accounts_without_a_password;

DROP TABLE oidc_identities;
DROP TABLE oidc_providers;

PRAGMA defer_foreign_keys = ON;
CREATE TEMP TABLE users_copy AS SELECT * FROM users;
DROP TABLE users;
-- Written as 0015 left it, so the schema is the same as before this migration.
CREATE TABLE users (
    id TEXT PRIMARY KEY,
    username TEXT NOT NULL COLLATE NOCASE UNIQUE,
    name TEXT NOT NULL,
    password_hash TEXT NOT NULL,
    is_admin INTEGER NOT NULL CHECK (is_admin IN (0, 1)),
    disabled_at INTEGER,
    created_at INTEGER NOT NULL,
    seq INTEGER NOT NULL
, invitations_seq INTEGER NOT NULL DEFAULT 0, rules_seq INTEGER NOT NULL DEFAULT 0, album_links_seq INTEGER NOT NULL DEFAULT 0) STRICT;
INSERT INTO users (
    id, username, name, password_hash, is_admin, disabled_at, created_at, seq, invitations_seq, rules_seq, album_links_seq
)
SELECT id, username, name, password_hash, is_admin, disabled_at, created_at, seq, invitations_seq, rules_seq, album_links_seq
FROM users_copy;
DROP TABLE users_copy;
