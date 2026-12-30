-- How the RAW of an asset is developed where its camera left no JPEG in it that is large enough: 1 by ImageMagick, dark and
-- flat, 2 by elea-raw, with the light of the small JPEG or, without one that can be read, brighter until a hundredth of a
-- channel is white. What elea-raw does not know becomes 1 once it was tried. An edit was made on one of these pictures and
-- stays on it. The pictures there are of the first kind.
ALTER TABLE assets ADD COLUMN raw_process INTEGER NOT NULL DEFAULT 2 CHECK (raw_process IN (1, 2));
UPDATE assets SET raw_process = 1 WHERE id IN (SELECT asset_id FROM resources WHERE camera_raw = 1);

-- The photos from before that nobody ever edited: whether their RAW is developed at all is `unknown` first, `due` ones are
-- and are to be drawn anew, and `redrawn` ones were, that many milliseconds after 1970. Those that show a large JPEG leave
-- the list. The first edit takes a photo off it, too; one made before it was drawn anew brings the picture back that it was
-- made on.
CREATE TABLE raw_redraws (
    asset_id TEXT PRIMARY KEY REFERENCES assets (id) ON DELETE CASCADE,
    state TEXT NOT NULL CHECK (state IN ('unknown', 'due', 'redrawn')),
    -- How often its file could not be read.
    attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    redrawn_at INTEGER,
    CHECK ((state = 'redrawn') = (redrawn_at IS NOT NULL))
) STRICT, WITHOUT ROWID;
CREATE INDEX raw_redraws_unknown ON raw_redraws (attempts, asset_id DESC) WHERE state = 'unknown';
INSERT INTO raw_redraws (asset_id, state) SELECT id, 'unknown' FROM assets
    WHERE raw_process = 1 AND id NOT IN (SELECT asset_id FROM edits) AND id NOT IN (SELECT asset_id FROM edit_history);
