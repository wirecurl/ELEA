ALTER TABLE imports DROP COLUMN automatic;
DROP TABLE folder_files;
DROP TABLE folder_import;
DELETE FROM schedules WHERE name = 'folder';
