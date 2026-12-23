-- With `location_fixed` the asset's `latitude` and `longitude` win over the GPS in its files, also when they are NULL:
-- then it has no location. `capture_fixed` is the same for the capture time. What the files say stays in `resources`.
ALTER TABLE assets ADD COLUMN location_fixed INTEGER NOT NULL DEFAULT 0 CHECK (location_fixed IN (0, 1));
UPDATE assets SET location_fixed = 1 WHERE latitude IS NOT NULL;

-- What a correction of a capture time or location replaced, to undo it while its command is kept. `seq` orders the
-- corrections of an asset. Without `fixed` the asset had what its files say, and there are no values.
CREATE TABLE replaced_corrections (
    command_id TEXT NOT NULL REFERENCES commands (id) ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED,
    asset_id TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    field TEXT NOT NULL CHECK (field IN ('capture', 'location')),
    seq INTEGER NOT NULL,
    fixed INTEGER NOT NULL CHECK (fixed IN (0, 1)),
    captured_local INTEGER,
    captured_nanos INTEGER,
    captured_offset INTEGER,
    capture_source TEXT,
    latitude REAL,
    longitude REAL,
    altitude REAL,
    PRIMARY KEY (command_id, asset_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX replaced_corrections_asset ON replaced_corrections (asset_id, field, seq);
