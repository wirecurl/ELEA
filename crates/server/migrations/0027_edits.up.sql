-- The edit of a photo: its settings as JSON and the picture last drawn of one, which the photo shows. That is of
-- earlier settings while `state` is not 'ready', and missing until the first was drawn. What the asset itself says of
-- its size and hashes stays that of the file, so removing the edit leaves everything as it was.
CREATE TABLE edits (
    asset_id TEXT PRIMARY KEY REFERENCES assets (id) ON DELETE CASCADE,
    settings TEXT NOT NULL CHECK (json_valid(settings)),
    state TEXT NOT NULL CHECK (state IN ('pending', 'ready', 'failed')),
    -- Names the drawn files, new each time.
    rendering_id TEXT UNIQUE,
    rendered_settings TEXT CHECK (json_valid(rendered_settings)),
    rendered_at INTEGER,
    -- The file it was drawn from and its size as displayed.
    source_sha256 TEXT,
    source_width INTEGER CHECK (source_width > 0),
    source_height INTEGER CHECK (source_height > 0),
    -- The full-size picture.
    sha256 TEXT,
    size INTEGER CHECK (size > 0),
    width INTEGER CHECK (width > 0),
    height INTEGER CHECK (height > 0),
    thumbhash BLOB,
    CHECK (state <> 'ready' OR rendered_settings IS settings),
    CHECK (iif(rendering_id IS NULL,
        coalesce(rendered_settings, rendered_at, source_sha256, source_width, source_height, sha256, size, width,
            height, thumbhash) IS NULL,
        rendered_settings IS NOT NULL AND rendered_at IS NOT NULL AND source_sha256 IS NOT NULL
            AND source_width IS NOT NULL AND source_height IS NOT NULL AND sha256 IS NOT NULL AND size IS NOT NULL
            AND width IS NOT NULL AND height IS NOT NULL AND thumbhash IS NOT NULL))
) STRICT;

-- What a command that edits photos replaced, to undo it while the command is kept. `seq` orders the edits of an
-- asset. Without `settings` the asset had no edit.
CREATE TABLE replaced_edits (
    command_id TEXT NOT NULL REFERENCES commands (id) ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED,
    asset_id TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    settings TEXT CHECK (json_valid(settings)),
    PRIMARY KEY (command_id, asset_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX replaced_edits_asset ON replaced_edits (asset_id, seq);
