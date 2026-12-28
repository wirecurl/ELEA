-- What the `.xmp` files beside photos say. The newest one of an asset counts, by `written_at`. `rating` is 0 where it says
-- that there are no stars and NULL where it does not speak of them; `keywords` is a JSON list.
CREATE TABLE sidecars (
    resource_id TEXT PRIMARY KEY REFERENCES resources (id) ON DELETE CASCADE,
    written_at INTEGER NOT NULL,
    rating INTEGER CHECK (rating BETWEEN 0 AND 5),
    keywords TEXT NOT NULL CHECK (json_valid(keywords)),
    caption TEXT
) STRICT, WITHOUT ROWID;

-- Whether somebody, or an import from elsewhere, decided about the caption of an asset, be it that it has none, or a
-- sidecar gave it. Nobody knows of those without a row.
CREATE TABLE caption_origins (
    asset_id TEXT PRIMARY KEY REFERENCES assets (id) ON DELETE CASCADE,
    chosen INTEGER NOT NULL CHECK (chosen IN (0, 1))
) STRICT, WITHOUT ROWID;

-- A keyword only files name goes when they do not any more. Where those from before come from is not known, so they stay.
ALTER TABLE asset_keywords ADD COLUMN chosen INTEGER NOT NULL DEFAULT 1 CHECK (chosen IN (0, 1));

-- An import brings `.xmp` files as well. Each is `part_of` its photo and may name the ending of that in `beside`. `told`
-- marks one that a photo from before the import got stars, keywords or a caption from.
CREATE TEMP TABLE kept_entries AS SELECT * FROM import_entries;
DROP TABLE import_entries;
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
    -- A `sidecar` is Google's description of a photo.
    kind TEXT NOT NULL CHECK (kind IN ('photo', 'video', 'sidecar', 'xmp', 'album', 'other')),
    size INTEGER NOT NULL CHECK (size >= 0),
    modified_at INTEGER,
    sha256 TEXT,
    -- What Google says about the file, as JSON.
    facts TEXT,
    beside TEXT,
    -- Whether the file itself says when it was taken; NULL when nobody looked.
    dated INTEGER CHECK (dated IN (0, 1)),
    known TEXT CHECK (known IN ('present', 'deleted', 'trashed')),
    same_as INTEGER,
    part_of INTEGER,
    part_role TEXT CHECK (part_role IN ('edited', 'motion', 'xmp')),
    outcome TEXT CHECK (outcome IN ('created', 'extended', 'present', 'skipped', 'failed', 'undone')),
    -- Why it was skipped or failed, or what to know about it although it came in.
    reason TEXT,
    asset_id TEXT,
    told INTEGER NOT NULL DEFAULT 0 CHECK (told IN (0, 1)),
    CHECK ((part_of IS NULL) = (part_role IS NULL))
) STRICT;
INSERT INTO import_entries (id, import_id, file_id, position, path, raw_path, directory, name, kind, size, modified_at, sha256,
    facts, dated, known, same_as, part_of, part_role, outcome, reason, asset_id)
SELECT id, import_id, file_id, position, path, raw_path, directory, name, kind, size, modified_at, sha256,
    facts, dated, known, same_as, part_of, part_role, outcome, reason, asset_id FROM kept_entries;
DROP TABLE kept_entries;
CREATE INDEX import_entries_outcome ON import_entries (import_id, outcome, id, kind, same_as);
CREATE INDEX import_entries_directory ON import_entries (import_id, directory);
CREATE INDEX import_entries_sha256 ON import_entries (import_id, sha256) WHERE sha256 IS NOT NULL;
CREATE INDEX import_entries_file ON import_entries (file_id, position);
CREATE INDEX import_entries_same ON import_entries (same_as) WHERE same_as IS NOT NULL;
CREATE INDEX import_entries_asset ON import_entries (asset_id) WHERE asset_id IS NOT NULL;
CREATE INDEX import_entries_told ON import_entries (import_id, asset_id) WHERE told = 1;
