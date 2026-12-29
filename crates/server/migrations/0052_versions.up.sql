-- The name a state of a photo is kept under. What gave or took it, for the undo of that, and what the state was called
-- before.
ALTER TABLE edit_history ADD COLUMN version TEXT CHECK (length(version) BETWEEN 1 AND 80);
ALTER TABLE edit_history ADD COLUMN version_command_id TEXT;
ALTER TABLE edit_history ADD COLUMN version_before TEXT;
CREATE UNIQUE INDEX edit_history_version ON edit_history (asset_id, version) WHERE version IS NOT NULL;
CREATE INDEX edit_history_version_command ON edit_history (version_command_id) WHERE version_command_id IS NOT NULL;
