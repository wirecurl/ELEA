-- Whether every user may import from the server's import folder, or only admins.
ALTER TABLE settings ADD COLUMN import_folder_open INTEGER NOT NULL DEFAULT 0 CHECK (import_folder_open IN (0, 1));

-- Imports of Google Takeouts, folders and archives. Uploaded files wait in `imports/<import>/<file>` beside the
-- originals until the import is through; `folder` instead names a folder below the server's import folder, whose files
-- are only read. `changed_at` moves with every step of the user or the server; an open import left alone expires.
CREATE TABLE imports (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users (id),
    folder TEXT,
    state TEXT NOT NULL CHECK (state IN (
        'collecting', 'scanning', 'ready', 'running', 'paused', 'failed', 'done', 'cancelled', 'undoing', 'undone'
    )),
    -- Why it paused or failed, as an error code.
    problem TEXT,
    -- What the user chose when they started it.
    albums INTEGER NOT NULL DEFAULT 1 CHECK (albums IN (0, 1)),
    archived INTEGER NOT NULL DEFAULT 1 CHECK (archived IN (0, 1)),
    others INTEGER NOT NULL DEFAULT 1 CHECK (others IN (0, 1)),
    library TEXT CHECK (library IN ('personal', 'shared')),
    -- What the scan found, as JSON.
    preview TEXT,
    -- The bytes of uploaded files removed after they were imported.
    freed INTEGER NOT NULL DEFAULT 0 CHECK (freed >= 0),
    created_at INTEGER NOT NULL,
    changed_at INTEGER NOT NULL,
    started_at INTEGER,
    finished_at INTEGER
) STRICT;
CREATE INDEX imports_user ON imports (user_id);
CREATE UNIQUE INDEX imports_open ON imports (user_id) WHERE state NOT IN ('done', 'cancelled', 'undone');

-- What an import reads: uploaded archives and single files, or the folder on the server and the archives in it. The
-- name is a path below what the user picked.
CREATE TABLE import_files (
    id TEXT PRIMARY KEY,
    import_id TEXT NOT NULL REFERENCES imports (id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('archive', 'file', 'folder')),
    name TEXT NOT NULL,
    length INTEGER NOT NULL CHECK (length >= 0),
    received INTEGER NOT NULL CHECK (received BETWEEN 0 AND length),
    modified_at INTEGER,
    state TEXT NOT NULL CHECK (state IN ('arriving', 'complete', 'scanned', 'removed')),
    -- Why it cannot be read, or not to its end.
    problem TEXT,
    created_at INTEGER NOT NULL,
    UNIQUE (import_id, name)
) STRICT;

-- The files found in them. `directory` joins what belongs together across the parts of a Takeout. `same_as` is an
-- entry with the same bytes that is imported in its place, `part_of` the photo an edited version or the video of a
-- Live Photo belongs to. No foreign key to the asset: an entry outlives it.
CREATE TABLE import_entries (
    id INTEGER PRIMARY KEY,
    import_id TEXT NOT NULL REFERENCES imports (id) ON DELETE CASCADE,
    file_id TEXT NOT NULL REFERENCES import_files (id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    path TEXT NOT NULL,
    -- The path as the folder on the server has it, when that is not `path`.
    raw_path BLOB,
    directory TEXT NOT NULL,
    name TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('photo', 'video', 'sidecar', 'album', 'other')),
    size INTEGER NOT NULL CHECK (size >= 0),
    modified_at INTEGER,
    sha256 TEXT,
    -- What Google says about the file, as JSON.
    facts TEXT,
    -- Whether the file itself says when it was taken; NULL when nobody looked.
    dated INTEGER CHECK (dated IN (0, 1)),
    known TEXT CHECK (known IN ('present', 'deleted', 'trashed')),
    same_as INTEGER,
    part_of INTEGER,
    part_role TEXT CHECK (part_role IN ('edited', 'motion')),
    outcome TEXT CHECK (outcome IN ('created', 'extended', 'present', 'skipped', 'failed', 'undone')),
    -- Why it was skipped or failed, or what to know about it although it came in.
    reason TEXT,
    asset_id TEXT,
    CHECK ((part_of IS NULL) = (part_role IS NULL))
) STRICT;
-- Holds all that counting how far an import is needs, which a client asks for every few seconds.
CREATE INDEX import_entries_outcome ON import_entries (import_id, outcome, id, kind, same_as);
CREATE INDEX import_entries_directory ON import_entries (import_id, directory);
CREATE INDEX import_entries_sha256 ON import_entries (import_id, sha256) WHERE sha256 IS NOT NULL;
CREATE INDEX import_entries_file ON import_entries (file_id, position);
CREATE INDEX import_entries_same ON import_entries (same_as) WHERE same_as IS NOT NULL;
CREATE INDEX import_entries_asset ON import_entries (asset_id) WHERE asset_id IS NOT NULL;

-- The directories that are albums, and the album each became. `created` when this import made it.
CREATE TABLE import_albums (
    import_id TEXT NOT NULL REFERENCES imports (id) ON DELETE CASCADE,
    directory TEXT NOT NULL,
    title TEXT NOT NULL,
    album_id TEXT,
    created INTEGER NOT NULL DEFAULT 0 CHECK (created IN (0, 1)),
    PRIMARY KEY (import_id, directory)
) STRICT, WITHOUT ROWID;

-- What imports did, kept after them so that the next one neither repeats it nor undoes what the user changed since:
-- the album a directory became, which assets were put in it, and which fields of an asset were filled.
CREATE TABLE imported_albums (
    user_id TEXT NOT NULL REFERENCES users (id),
    directory TEXT NOT NULL,
    title TEXT NOT NULL,
    album_id TEXT NOT NULL REFERENCES albums (id) ON DELETE CASCADE,
    PRIMARY KEY (user_id, directory, title)
) STRICT, WITHOUT ROWID;
CREATE INDEX imported_albums_album ON imported_albums (album_id);

CREATE TABLE imported_album_assets (
    album_id TEXT NOT NULL REFERENCES albums (id) ON DELETE CASCADE,
    asset_id TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    PRIMARY KEY (album_id, asset_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX imported_album_assets_asset ON imported_album_assets (asset_id);

CREATE TABLE imported_fields (
    asset_id TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    field TEXT NOT NULL CHECK (field IN ('favourite', 'archived', 'caption', 'capture', 'location')),
    PRIMARY KEY (asset_id, field)
) STRICT, WITHOUT ROWID;
