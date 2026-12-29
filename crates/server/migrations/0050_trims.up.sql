-- The part of a video that is shown, in milliseconds of its file, and the video last made of a part. That is of an
-- earlier one while `state` is not 'ready', and missing until the first was made. What the asset itself says of its
-- length and hashes stays that of the file, so removing the trim leaves everything as it was.
CREATE TABLE trims (
    asset_id TEXT PRIMARY KEY REFERENCES assets (id) ON DELETE CASCADE,
    start_ms INTEGER NOT NULL CHECK (start_ms >= 0),
    end_ms INTEGER NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('pending', 'ready', 'failed')),
    -- Names the files made of it, new each time.
    rendering_id TEXT UNIQUE,
    rendered_start_ms INTEGER,
    rendered_end_ms INTEGER,
    -- The file it was made from.
    source_sha256 TEXT,
    thumbhash BLOB,
    -- How a download copies the part of the file: how much later it begins, and its media type. Missing when it cannot
    -- be copied and the video made of the part is all there is.
    copy_delay_ms INTEGER CHECK (copy_delay_ms >= 0),
    copy_type TEXT,
    CHECK (end_ms > start_ms),
    CHECK (state <> 'ready' OR (rendered_start_ms, rendered_end_ms) IS (start_ms, end_ms)),
    CHECK ((copy_delay_ms IS NULL) = (copy_type IS NULL)),
    CHECK (iif(rendering_id IS NULL,
        coalesce(rendered_start_ms, rendered_end_ms, source_sha256, thumbhash, copy_type) IS NULL,
        rendered_start_ms IS NOT NULL AND rendered_end_ms IS NOT NULL AND source_sha256 IS NOT NULL
            AND thumbhash IS NOT NULL))
) STRICT;

-- Every trim a video ever had, in the order of `id`; what it shows now is in `trims`. Without times it showed all.
-- `command_id` finds the trims to undo and outlives the command.
CREATE TABLE trim_history (
    id INTEGER PRIMARY KEY,
    asset_id TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    command_id TEXT,
    user_id TEXT REFERENCES users (id) ON DELETE SET NULL,
    created_at INTEGER NOT NULL,
    action TEXT NOT NULL CHECK (action IN ('trimmed', 'reset', 'undone', 'takenOver')),
    start_ms INTEGER,
    end_ms INTEGER,
    undone INTEGER NOT NULL DEFAULT 0 CHECK (undone IN (0, 1)),
    CHECK ((start_ms IS NULL) = (end_ms IS NULL))
) STRICT;
CREATE INDEX trim_history_asset ON trim_history (asset_id, id);
CREATE INDEX trim_history_command ON trim_history (command_id) WHERE command_id IS NOT NULL;
CREATE INDEX trim_history_user ON trim_history (user_id) WHERE user_id IS NOT NULL;
