-- A user drew the frame of the face, or moved it: the server never moves it. `model` is empty while no model found
-- the face too.
ALTER TABLE faces ADD COLUMN drawn INTEGER NOT NULL DEFAULT 0 CHECK (drawn IN (0, 1) AND (drawn = 1 OR model <> ''));

-- "This is not a face": what users took out of `faces`. The server does not store a face it finds at such a place
-- again. A frame only a user drew keeps nothing away; it is here to be brought back.
CREATE TABLE dismissed_faces (
    id TEXT PRIMARY KEY,
    asset_id TEXT NOT NULL REFERENCES assets (id),
    "left" REAL NOT NULL,
    top REAL NOT NULL,
    width REAL NOT NULL,
    height REAL NOT NULL,
    pixels REAL NOT NULL,
    score REAL NOT NULL,
    clarity REAL NOT NULL,
    model TEXT NOT NULL,
    drawn INTEGER NOT NULL CHECK (drawn IN (0, 1)),
    -- The command that dismissed it; missing in a copy, which nothing brings back.
    edit_id TEXT,
    created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX dismissed_faces_asset ON dismissed_faces (asset_id);
CREATE INDEX dismissed_faces_edit ON dismissed_faces (edit_id) WHERE edit_id IS NOT NULL;

-- Where a command put the frame of a face, and where it was before; that is missing for a face the command added.
CREATE TABLE people_edit_places (
    edit_id TEXT NOT NULL,
    face_id TEXT NOT NULL,
    "left" REAL,
    top REAL,
    width REAL,
    height REAL,
    new_left REAL NOT NULL,
    new_top REAL NOT NULL,
    new_width REAL NOT NULL,
    new_height REAL NOT NULL,
    PRIMARY KEY (edit_id, face_id)
) STRICT, WITHOUT ROWID;

-- The people a dismissed face had in libraries its asset left.
CREATE TABLE people_edit_former_people (
    edit_id TEXT NOT NULL,
    face_id TEXT NOT NULL,
    person_id TEXT NOT NULL,
    by_hand INTEGER NOT NULL,
    PRIMARY KEY (edit_id, face_id, person_id)
) STRICT, WITHOUT ROWID;
