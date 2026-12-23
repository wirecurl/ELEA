DROP TABLE replaced_corrections;
-- Without the flag no location means what the files say, so a removed one comes back and its place is looked up.
UPDATE assets SET place_checked = 0 WHERE location_fixed = 1 AND latitude IS NULL;
ALTER TABLE assets DROP COLUMN location_fixed;
