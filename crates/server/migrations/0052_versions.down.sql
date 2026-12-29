DROP INDEX edit_history_version_command;
DROP INDEX edit_history_version;
ALTER TABLE edit_history DROP COLUMN version_before;
ALTER TABLE edit_history DROP COLUMN version_command_id;
ALTER TABLE edit_history DROP COLUMN version;
