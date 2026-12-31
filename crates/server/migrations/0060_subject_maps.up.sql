-- Where the subject of a photo is: PNGs in 8-bit grey of the shape of the photo as its file is displayed, 255 where all is
-- subject. Edits and their history name a map by its hash, so each stays as long as its photo, whatever is found later.
CREATE TABLE subject_maps (
    asset_id TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    sha256 TEXT NOT NULL CHECK (length(sha256) = 64 AND sha256 NOT GLOB '*[^0-9a-f]*'),
    content BLOB NOT NULL,
    PRIMARY KEY (asset_id, sha256)
) STRICT;

-- What a model last found in a photo, and in which file of it. Without `map_sha256` it found no subject.
CREATE TABLE subject_findings (
    asset_id TEXT PRIMARY KEY REFERENCES assets (id) ON DELETE CASCADE,
    model TEXT NOT NULL,
    source_sha256 TEXT NOT NULL,
    map_sha256 TEXT,
    FOREIGN KEY (asset_id, map_sha256) REFERENCES subject_maps (asset_id, sha256)
) STRICT, WITHOUT ROWID;

ALTER TABLE settings ADD COLUMN subjects_enabled INTEGER NOT NULL DEFAULT 0 CHECK (subjects_enabled IN (0, 1));
