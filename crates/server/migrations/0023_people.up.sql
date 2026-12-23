-- Faces are found only once an admin turned them on and accepted the licence of the models.
ALTER TABLE settings ADD COLUMN faces_enabled INTEGER NOT NULL DEFAULT 0 CHECK (faces_enabled IN (0, 1));
ALTER TABLE settings ADD COLUMN faces_licence_accepted_at INTEGER;
ALTER TABLE settings ADD COLUMN faces_licence_accepted_by TEXT;

-- The people of a library. One without a name is a group of faces the server found, or a user took apart.
-- `cover_face_id` is the face shown for the person: `chosen_cover_face_id`, which a user picked, while its photo is
-- there and outside the trash, else one the server picks.
CREATE TABLE people (
    id TEXT PRIMARY KEY,
    library_id TEXT NOT NULL REFERENCES libraries (id),
    name TEXT CHECK (name IS NULL OR length(name) BETWEEN 1 AND 100),
    hidden INTEGER NOT NULL DEFAULT 0 CHECK (hidden IN (0, 1)),
    cover_face_id TEXT,
    chosen_cover_face_id TEXT,
    created_at INTEGER NOT NULL,
    seq INTEGER NOT NULL
) STRICT;
CREATE INDEX people_library ON people (library_id, seq, id);

-- The faces in the photos. The box is in fractions of the photo's width and height. `library_id` is that of the
-- asset, kept here for the index sync reads by. `by_hand` marks a person a user gave the face, which the server never
-- changes. `vector` holds int8 values, scaled to its largest; it is missing for faces the current model did not find.
-- `pending` marks what the grouping has to look at: a face without a person, or one whose person is new to it.
CREATE TABLE faces (
    id TEXT PRIMARY KEY,
    asset_id TEXT NOT NULL REFERENCES assets (id),
    library_id TEXT NOT NULL REFERENCES libraries (id),
    "left" REAL NOT NULL,
    top REAL NOT NULL,
    width REAL NOT NULL,
    height REAL NOT NULL,
    pixels REAL NOT NULL,
    score REAL NOT NULL,
    clarity REAL NOT NULL,
    model TEXT NOT NULL,
    vector BLOB,
    person_id TEXT REFERENCES people (id),
    by_hand INTEGER NOT NULL DEFAULT 0 CHECK (by_hand IN (0, 1) AND (by_hand = 0 OR person_id IS NOT NULL)),
    suggested_person_id TEXT REFERENCES people (id),
    pending INTEGER NOT NULL DEFAULT 1 CHECK (pending IN (0, 1)),
    created_at INTEGER NOT NULL,
    seq INTEGER NOT NULL
) STRICT;
CREATE INDEX faces_asset ON faces (asset_id);
CREATE INDEX faces_library ON faces (library_id, seq, id);
CREATE INDEX faces_person ON faces (person_id, asset_id) WHERE person_id IS NOT NULL;
CREATE INDEX faces_suggested ON faces (suggested_person_id) WHERE suggested_person_id IS NOT NULL;
CREATE INDEX faces_pending ON faces (library_id) WHERE pending = 1;

-- The assets whose faces were looked for, by the model that did. A row of another model counts as missing.
CREATE TABLE face_scans (
    asset_id TEXT PRIMARY KEY REFERENCES assets (id),
    model TEXT NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;

-- "Not this person": the server does not give the face to the person again.
CREATE TABLE face_rejections (
    face_id TEXT NOT NULL REFERENCES faces (id),
    person_id TEXT NOT NULL REFERENCES people (id),
    PRIMARY KEY (face_id, person_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX face_rejections_person ON face_rejections (person_id);

-- The person a face had in a library its asset left, for when it comes back. Never shown.
CREATE TABLE face_former_people (
    face_id TEXT NOT NULL REFERENCES faces (id),
    person_id TEXT NOT NULL REFERENCES people (id),
    by_hand INTEGER NOT NULL CHECK (by_hand IN (0, 1)),
    PRIMARY KEY (face_id, person_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX face_former_people_person ON face_former_people (person_id);

-- Pairs of people, each once in the order of their ids: those users said are not the same, and those whose faces are
-- so alike that a user should say.
CREATE TABLE people_apart (
    person_id TEXT NOT NULL REFERENCES people (id),
    other_id TEXT NOT NULL REFERENCES people (id),
    PRIMARY KEY (person_id, other_id),
    CHECK (person_id < other_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX people_apart_other ON people_apart (other_id);
CREATE TABLE people_alike (
    person_id TEXT NOT NULL REFERENCES people (id),
    other_id TEXT NOT NULL REFERENCES people (id),
    similarity REAL NOT NULL,
    PRIMARY KEY (person_id, other_id),
    CHECK (person_id < other_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX people_alike_other ON people_alike (other_id);
-- Moves when the suggestions of the library change, which are not synced.
ALTER TABLE libraries ADD COLUMN people_seq INTEGER NOT NULL DEFAULT 0;

-- What a command changed about people, so it can be undone for a while: the state before of each face and person it
-- touched, and the decisions it added or took away. No foreign keys: what they name may be gone by then.
CREATE TABLE people_edits (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL,
    library_id TEXT NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;
CREATE TABLE people_edit_faces (
    edit_id TEXT NOT NULL,
    face_id TEXT NOT NULL,
    person_id TEXT,
    by_hand INTEGER NOT NULL,
    suggested_person_id TEXT,
    -- The person the command gave the face; the undo leaves faces alone that have another one by then.
    new_person_id TEXT,
    PRIMARY KEY (edit_id, face_id)
) STRICT, WITHOUT ROWID;
CREATE TABLE people_edit_people (
    edit_id TEXT NOT NULL,
    person_id TEXT NOT NULL,
    name TEXT,
    hidden INTEGER NOT NULL,
    chosen_cover_face_id TEXT,
    -- NULL for a person the command created.
    created_at INTEGER,
    -- The name after the command; the undo leaves a later one alone.
    new_name TEXT,
    PRIMARY KEY (edit_id, person_id)
) STRICT, WITHOUT ROWID;
CREATE TABLE people_edit_rejections (
    edit_id TEXT NOT NULL,
    face_id TEXT NOT NULL,
    person_id TEXT NOT NULL,
    added INTEGER NOT NULL,
    PRIMARY KEY (edit_id, face_id, person_id)
) STRICT, WITHOUT ROWID;
CREATE TABLE people_edit_apart (
    edit_id TEXT NOT NULL,
    person_id TEXT NOT NULL,
    other_id TEXT NOT NULL,
    added INTEGER NOT NULL,
    PRIMARY KEY (edit_id, person_id, other_id)
) STRICT, WITHOUT ROWID;

-- What left a library, for the tombstones of sync. The faces of an asset that is gone go with it. A face departure
-- without a face stands for all faces of the library; those that stay follow it as changed.
CREATE TABLE person_departures (
    person_id TEXT NOT NULL,
    library_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX person_departures_seq ON person_departures (seq);
CREATE TABLE face_departures (
    face_id TEXT,
    library_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX face_departures_seq ON face_departures (seq);
