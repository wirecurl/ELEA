-- Accounts may have no password: one created through an OIDC provider signs in there until its user sets one. SQLite
-- cannot drop NOT NULL in place, so the table is rebuilt; deferred foreign keys let the rows referring to users wait
-- until the copies are back, and are checked at commit.
PRAGMA defer_foreign_keys = ON;
CREATE TEMP TABLE users_copy AS SELECT * FROM users;
DROP TABLE users;
CREATE TABLE users (
    id TEXT PRIMARY KEY,
    username TEXT NOT NULL COLLATE NOCASE UNIQUE,
    name TEXT NOT NULL,
    password_hash TEXT,
    is_admin INTEGER NOT NULL CHECK (is_admin IN (0, 1)),
    disabled_at INTEGER,
    created_at INTEGER NOT NULL,
    seq INTEGER NOT NULL,
    invitations_seq INTEGER NOT NULL DEFAULT 0,
    rules_seq INTEGER NOT NULL DEFAULT 0,
    album_links_seq INTEGER NOT NULL DEFAULT 0
) STRICT;
INSERT INTO users (
    id, username, name, password_hash, is_admin, disabled_at, created_at, seq, invitations_seq, rules_seq, album_links_seq
)
SELECT id, username, name, password_hash, is_admin, disabled_at, created_at, seq, invitations_seq, rules_seq, album_links_seq
FROM users_copy;
DROP TABLE users_copy;

-- OIDC providers an admin set up. The client secret is sealed with the server's secret key, the provider id as
-- associated data. The issuer cannot change once saved, since subjects are unique only per issuer.
CREATE TABLE oidc_providers (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    issuer TEXT NOT NULL UNIQUE,
    client_id TEXT NOT NULL,
    client_secret BLOB NOT NULL,
    enabled INTEGER NOT NULL CHECK (enabled IN (0, 1)),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;

-- An account at a provider, named by its subject, that signs in as `user_id`; a user has at most one per provider.
CREATE TABLE oidc_identities (
    provider_id TEXT NOT NULL REFERENCES oidc_providers (id),
    subject TEXT NOT NULL,
    user_id TEXT NOT NULL REFERENCES users (id),
    created_at INTEGER NOT NULL,
    PRIMARY KEY (provider_id, subject),
    UNIQUE (provider_id, user_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX oidc_identities_user ON oidc_identities (user_id);
