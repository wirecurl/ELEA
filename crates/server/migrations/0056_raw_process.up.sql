-- How the RAW of an asset is developed where its camera left no JPEG in it that is large enough: 1 by ImageMagick, dark and
-- flat, 2 by elea-raw with the light of the small JPEG. What cannot be developed the second way becomes 1 once it was
-- tried. An edit was made on one of these pictures and stays on it. The pictures there are of the first kind.
ALTER TABLE assets ADD COLUMN raw_process INTEGER NOT NULL DEFAULT 2 CHECK (raw_process IN (1, 2));
UPDATE assets SET raw_process = 1 WHERE id IN (SELECT asset_id FROM resources WHERE camera_raw = 1);
