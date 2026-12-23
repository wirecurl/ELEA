ALTER TABLE users DROP COLUMN shared_albums_seq;
DROP TABLE replaced_album_entries;
-- What members added stays in the album; its owner is shown only what they see in their own libraries.
CREATE TEMP TABLE kept_entries AS SELECT album_id, asset_id, added_at, seq FROM album_assets;
DROP TABLE album_assets;
CREATE TABLE album_assets (
    album_id TEXT NOT NULL REFERENCES albums (id),
    asset_id TEXT NOT NULL REFERENCES assets (id),
    added_at INTEGER NOT NULL,
    seq INTEGER NOT NULL,
    PRIMARY KEY (album_id, asset_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX album_assets_asset ON album_assets (asset_id);
INSERT INTO album_assets (album_id, asset_id, added_at, seq) SELECT album_id, asset_id, added_at, seq FROM kept_entries;
DROP TABLE kept_entries;
ALTER TABLE albums DROP COLUMN allow_downloads;
DROP TABLE album_members;
