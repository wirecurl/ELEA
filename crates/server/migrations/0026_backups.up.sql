-- The files a user deleted for good, by hash, so their devices do not back them up again. It says that somebody had a
-- file, so it is the user's own: shown to nobody else, and gone with the account.
CREATE TABLE deleted_files (
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    sha256 TEXT NOT NULL CHECK (length(sha256) = 64 AND sha256 NOT GLOB '*[^0-9a-f]*'),
    deleted_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, sha256)
) STRICT, WITHOUT ROWID;
