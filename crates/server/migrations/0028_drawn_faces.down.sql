DROP TABLE people_edit_former_people;
DROP TABLE people_edit_places;
-- What was dismissed is looked for again.
DELETE FROM face_scans WHERE asset_id IN (SELECT asset_id FROM dismissed_faces);
DROP TABLE dismissed_faces;
ALTER TABLE faces DROP COLUMN drawn;
