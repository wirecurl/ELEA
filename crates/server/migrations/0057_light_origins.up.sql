-- How the picture of a photo comes from the sensor data of its RAW, by the hashes of both files. Edits that start from
-- the data are drawn by it, so it is found once and stays: another one would draw them differently. Where the data
-- cannot be used, `refusal` says why; a version that can use more of it deletes those rows.
CREATE TABLE light_origins (
    raw_sha256 TEXT NOT NULL REFERENCES blobs (sha256) ON DELETE CASCADE,
    picture_sha256 TEXT NOT NULL REFERENCES blobs (sha256) ON DELETE CASCADE,
    -- How the picture is developed where it is that of the RAW itself, as in `assets`.
    raw_process INTEGER NOT NULL CHECK (raw_process IN (1, 2)),
    -- The `raw` of the edits that it is for.
    process INTEGER NOT NULL,
    origin TEXT,
    refusal TEXT CHECK (refusal IN ('unsupported', 'damaged', 'too_large', 'unlike')),
    PRIMARY KEY (raw_sha256, picture_sha256, raw_process, process),
    CHECK ((origin IS NULL) <> (refusal IS NULL))
) STRICT, WITHOUT ROWID;
CREATE INDEX light_origins_picture ON light_origins (picture_sha256);
