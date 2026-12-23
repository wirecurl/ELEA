ALTER TABLE settings DROP COLUMN snapshots_since;
DROP TABLE alerts_seen;
DROP TABLE alerts;
DROP TABLE device_backups;
ALTER TABLE users DROP COLUMN deleted_files_forgotten_at;
DROP TABLE deleted_files;
