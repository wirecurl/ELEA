CREATE TABLE replaced_edits (
    command_id TEXT NOT NULL REFERENCES commands (id) ON DELETE CASCADE DEFERRABLE INITIALLY DEFERRED,
    asset_id TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    settings TEXT CHECK (json_valid(settings)),
    PRIMARY KEY (command_id, asset_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX replaced_edits_asset ON replaced_edits (asset_id, seq);

INSERT INTO replaced_edits (command_id, asset_id, seq, settings)
SELECT command_id, asset_id, id, before FROM (
    SELECT command_id, asset_id, id, lag(settings) OVER (PARTITION BY asset_id ORDER BY id) AS before
    FROM edit_history WHERE NOT undone AND action <> 'undone'
) WHERE command_id IN (SELECT id FROM commands);
DROP TABLE presets;
DROP TABLE edit_history_luts;
DROP TABLE luts;
DROP TABLE edit_history;
ALTER TABLE edits DROP COLUMN geometry_id;
