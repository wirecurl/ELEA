-- The trips found in the photos and videos each user sees, which a job keeps up to date. `parts` is JSON: who took part
-- from which local time to which, in seconds. One that was named or hidden stays when it is no longer found, so that
-- what the user said of it holds when it is found again.
CREATE TABLE trips (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users (id),
    name TEXT,
    hidden INTEGER NOT NULL DEFAULT 0 CHECK (hidden IN (0, 1)),
    parts TEXT NOT NULL CHECK (json_valid(parts))
) STRICT, WITHOUT ROWID;
CREATE INDEX trips_user ON trips (user_id);
ALTER TABLE users ADD COLUMN trips_seq INTEGER NOT NULL DEFAULT 0;
-- The latest change in the library when trips were last looked for.
ALTER TABLE users ADD COLUMN trips_found_at INTEGER NOT NULL DEFAULT 0;
