-- A map shows all persons of a photo together as well. It is found with them, yet it has a finding of its own: that of the
-- persons names none, and a photo with one or nobody has no such map.
CREATE TEMP TABLE kept_persons AS
    SELECT asset_id, place, map_sha256, frame_left, frame_top, frame_width, frame_height FROM found_persons;
DROP TABLE found_persons;
CREATE TEMP TABLE kept_findings AS SELECT asset_id, kind, model, source_sha256, map_sha256 FROM subject_findings;
DROP TABLE subject_findings;
ALTER TABLE subject_maps RENAME TO kept_maps;
CREATE TABLE subject_maps (
    asset_id TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('subject', 'sky', 'person', 'everyone')),
    sha256 TEXT NOT NULL CHECK (length(sha256) = 64 AND sha256 NOT GLOB '*[^0-9a-f]*'),
    content BLOB NOT NULL,
    PRIMARY KEY (asset_id, kind, sha256)
) STRICT;
INSERT INTO subject_maps (asset_id, kind, sha256, content) SELECT asset_id, kind, sha256, content FROM kept_maps;
DROP TABLE kept_maps;

CREATE TABLE subject_findings (
    asset_id TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('subject', 'sky', 'person', 'everyone')),
    model TEXT NOT NULL,
    source_sha256 TEXT NOT NULL,
    map_sha256 TEXT CHECK (kind <> 'person' OR map_sha256 IS NULL),
    PRIMARY KEY (asset_id, kind),
    FOREIGN KEY (asset_id, kind, map_sha256) REFERENCES subject_maps (asset_id, kind, sha256)
) STRICT, WITHOUT ROWID;
INSERT INTO subject_findings (asset_id, kind, model, source_sha256, map_sha256)
    SELECT asset_id, kind, model, source_sha256, map_sha256 FROM kept_findings;
DROP TABLE kept_findings;

CREATE TABLE found_persons (
    asset_id TEXT NOT NULL,
    kind TEXT NOT NULL DEFAULT 'person' CHECK (kind = 'person'),
    place INTEGER NOT NULL CHECK (place >= 0),
    map_sha256 TEXT NOT NULL,
    frame_left REAL NOT NULL,
    frame_top REAL NOT NULL,
    frame_width REAL NOT NULL,
    frame_height REAL NOT NULL,
    PRIMARY KEY (asset_id, place),
    FOREIGN KEY (asset_id, kind) REFERENCES subject_findings (asset_id, kind) ON DELETE CASCADE,
    FOREIGN KEY (asset_id, kind, map_sha256) REFERENCES subject_maps (asset_id, kind, sha256)
) STRICT, WITHOUT ROWID;
INSERT INTO found_persons (asset_id, place, map_sha256, frame_left, frame_top, frame_width, frame_height)
    SELECT asset_id, place, map_sha256, frame_left, frame_top, frame_width, frame_height FROM kept_persons;
DROP TABLE kept_persons;
