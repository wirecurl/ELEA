-- Edits name the maps of persons as well, so those stay. Nothing knows persons any more, so they count as subjects.
CREATE TEMP TABLE kept_findings AS
    SELECT asset_id, kind, model, source_sha256, map_sha256 FROM subject_findings WHERE kind <> 'person';
DROP TABLE found_persons;
DROP TABLE subject_findings;
ALTER TABLE subject_maps RENAME TO kept_maps;
CREATE TABLE subject_maps (
    asset_id TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('subject', 'sky')),
    sha256 TEXT NOT NULL CHECK (length(sha256) = 64 AND sha256 NOT GLOB '*[^0-9a-f]*'),
    content BLOB NOT NULL,
    PRIMARY KEY (asset_id, kind, sha256)
) STRICT;
INSERT OR IGNORE INTO subject_maps (asset_id, kind, sha256, content)
    SELECT asset_id, iif(kind = 'person', 'subject', kind), sha256, content FROM kept_maps;
DROP TABLE kept_maps;

CREATE TABLE subject_findings (
    asset_id TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('subject', 'sky')),
    model TEXT NOT NULL,
    source_sha256 TEXT NOT NULL,
    map_sha256 TEXT,
    PRIMARY KEY (asset_id, kind),
    FOREIGN KEY (asset_id, kind, map_sha256) REFERENCES subject_maps (asset_id, kind, sha256)
) STRICT, WITHOUT ROWID;
INSERT INTO subject_findings (asset_id, kind, model, source_sha256, map_sha256)
    SELECT asset_id, kind, model, source_sha256, map_sha256 FROM kept_findings;
DROP TABLE kept_findings;
