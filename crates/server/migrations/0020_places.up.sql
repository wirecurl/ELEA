-- The places of the geocoding dataset that assets were taken at, by GeoNames id. `country` is an ISO 3166-1 code.
CREATE TABLE places (
    id INTEGER PRIMARY KEY CHECK (id > 0),
    city TEXT NOT NULL,
    region TEXT,
    country TEXT NOT NULL CHECK (length(country) = 2 AND country NOT GLOB '*[^A-Z]*'),
    latitude REAL NOT NULL CHECK (latitude BETWEEN -90 AND 90),
    longitude REAL NOT NULL CHECK (longitude BETWEEN -180 AND 180)
) STRICT;

-- The dataset the places were looked up in; a server with another one looks up every asset again.
CREATE TABLE place_dataset (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    version TEXT
) STRICT;
INSERT INTO place_dataset (id) VALUES (1);

-- `place_checked` is 0 while the asset's place is still to be looked up, as for every asset this migration finds.
ALTER TABLE assets ADD COLUMN place_id INTEGER REFERENCES places (id);
ALTER TABLE assets ADD COLUMN place_checked INTEGER NOT NULL DEFAULT 0 CHECK (place_checked IN (0, 1));
CREATE INDEX assets_place ON assets (place_id) WHERE place_id IS NOT NULL;
CREATE INDEX assets_place_unchecked ON assets (id) WHERE place_checked = 0;
