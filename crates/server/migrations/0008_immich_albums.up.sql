-- The Immich albums a source's import copied: the Elea album it made, empty once the user deleted that album so it is
-- never made again, and the name the import last gave it, which it changes only while the album still has it.
CREATE TABLE immich_albums (
    source_id TEXT NOT NULL REFERENCES immich_sources (id),
    immich_id TEXT NOT NULL,
    album_id TEXT UNIQUE REFERENCES albums (id),
    name TEXT NOT NULL,
    PRIMARY KEY (source_id, immich_id)
) STRICT, WITHOUT ROWID;

-- The assets of an Immich album, by Immich id, that the import put into its Elea album, so one the user took out
-- is not put back.
CREATE TABLE immich_album_assets (
    source_id TEXT NOT NULL,
    album_immich_id TEXT NOT NULL,
    immich_id TEXT NOT NULL,
    PRIMARY KEY (source_id, album_immich_id, immich_id),
    FOREIGN KEY (source_id, album_immich_id) REFERENCES immich_albums (source_id, immich_id)
) STRICT, WITHOUT ROWID;
