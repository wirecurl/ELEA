-- The daily import of what is new in a folder on the server, off until an admin chooses the folder. The photos go to
-- the user who chose it.
INSERT INTO schedules (name, enabled) VALUES ('folder', 0);
CREATE TABLE folder_import (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    user_id TEXT NOT NULL REFERENCES users (id),
    folder TEXT NOT NULL,
    -- The contribution rules decide without it.
    library TEXT CHECK (library IN ('personal', 'shared'))
) STRICT;
-- What it dealt with and passes over until its size or time changes, so that a run does not read everything again.
CREATE TABLE folder_files (
    path BLOB PRIMARY KEY,
    size INTEGER NOT NULL,
    modified_at INTEGER
) STRICT, WITHOUT ROWID;
ALTER TABLE imports ADD COLUMN automatic INTEGER NOT NULL DEFAULT 0 CHECK (automatic IN (0, 1));
