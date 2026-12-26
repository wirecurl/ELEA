DROP TABLE photo_codes;
DROP TABLE content_choices;
DROP TABLE photo_contents;
CREATE TEMP TABLE kept_traits AS SELECT trait, asset_id FROM asset_traits
    WHERE trait IN ('selfie', 'panorama', 'screenshot', 'raw', 'live', 'taken_over');
DROP TABLE asset_traits;
CREATE TABLE asset_traits (
    trait TEXT NOT NULL
        CHECK (trait IN ('selfie', 'panorama', 'screenshot', 'raw', 'live', 'taken_over')),
    asset_id TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    PRIMARY KEY (trait, asset_id)
) STRICT, WITHOUT ROWID;
INSERT INTO asset_traits (trait, asset_id) SELECT trait, asset_id FROM kept_traits;
DROP TABLE kept_traits;
CREATE INDEX asset_traits_asset ON asset_traits (asset_id);
