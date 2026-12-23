-- Where the video of a motion photo lies inside its file, in bytes.
ALTER TABLE resources ADD COLUMN clip_offset INTEGER CHECK (clip_offset > 0);
ALTER TABLE resources ADD COLUMN clip_length INTEGER
    CHECK (clip_length > 0 AND clip_offset IS NOT NULL OR clip_length IS NULL AND clip_offset IS NULL);

-- Photos from before clips were looked for: 1, and one more for each time the file could not be read.
ALTER TABLE resources ADD COLUMN clip_pending INTEGER NOT NULL DEFAULT 0 CHECK (clip_pending >= 0);
UPDATE resources SET clip_pending = 1 WHERE kind = 'image' AND metadata IS NOT NULL;
CREATE INDEX resources_clip_pending ON resources (clip_pending, id) WHERE clip_pending > 0;
