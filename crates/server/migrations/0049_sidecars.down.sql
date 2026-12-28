-- A server from before passes `.xmp` files over.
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
INSERT INTO import_entries (id, import_id, file_id, position, path, raw_path, directory, name, kind, size, modified_at, sha256,
    facts, dated, known, same_as, part_of, part_role, outcome, reason, asset_id)
SELECT id, import_id, file_id, position, path, raw_path, directory, name, kind, size, modified_at, sha256,
    facts, dated, known, same_as, part_of, part_role, outcome, reason, asset_id FROM kept_entries WHERE kind <> 'xmp';
INSERT INTO import_entries (id, import_id, file_id, position, path, raw_path, directory, name, kind, size, modified_at, sha256,
    outcome, reason)
SELECT id, import_id, file_id, position, path, raw_path, directory, name, 'other', size, modified_at, sha256,
    'skipped', 'notMedia' FROM kept_entries WHERE kind = 'xmp';
DROP TABLE kept_entries;
CREATE INDEX import_entries_outcome ON import_entries (import_id, outcome, id, kind, same_as);
CREATE INDEX import_entries_directory ON import_entries (import_id, directory);
CREATE INDEX import_entries_sha256 ON import_entries (import_id, sha256) WHERE sha256 IS NOT NULL;
CREATE INDEX import_entries_file ON import_entries (file_id, position);
CREATE INDEX import_entries_same ON import_entries (same_as) WHERE same_as IS NOT NULL;
CREATE INDEX import_entries_asset ON import_entries (asset_id) WHERE asset_id IS NOT NULL;

ALTER TABLE asset_keywords DROP COLUMN chosen;
DROP TABLE caption_origins;
DROP TABLE sidecars;
