DROP INDEX assets_place_unchecked;
DROP INDEX assets_place;
ALTER TABLE assets DROP COLUMN place_checked;
ALTER TABLE assets DROP COLUMN place_id;
DROP TABLE place_dataset;
DROP TABLE places;
