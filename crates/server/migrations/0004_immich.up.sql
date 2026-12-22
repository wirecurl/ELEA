-- Immich accounts whose assets are imported into the personal library of `user_id`, at most one per user. The API
-- key is sealed with the server's secret key, the source id as associated data.
CREATE TABLE immich_sources (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL UNIQUE REFERENCES users (id),
    base_url TEXT NOT NULL,
    api_key BLOB NOT NULL,
    immich_user_id TEXT NOT NULL,
    immich_user_name TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;
