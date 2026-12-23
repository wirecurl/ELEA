-- Names how the picture is turned and cropped, for as long as that stays; missing when it is as its file.
ALTER TABLE edits ADD COLUMN geometry_id TEXT;
UPDATE edits SET geometry_id = rendering_id;

-- Every edit a photo ever had, in the order of `id`; what it shows now is in `edits`. Without `settings` it showed its
-- file. `steps` holds the states in the editor before, each but the first as a JSON merge patch of the one before.
-- `command_id` finds the edits to undo and outlives the command.
CREATE TABLE edit_history (
    id INTEGER PRIMARY KEY,
    asset_id TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    command_id TEXT,
    user_id TEXT REFERENCES users (id) ON DELETE SET NULL,
    created_at INTEGER NOT NULL,
    action TEXT NOT NULL
        CHECK (action IN ('edited', 'turned', 'copied', 'styled', 'reset', 'undone', 'takenOver')),
    -- The preset that was applied.
    name TEXT,
    settings TEXT CHECK (json_valid(settings)),
    steps TEXT CHECK (json_type(steps) = 'array'),
    undone INTEGER NOT NULL DEFAULT 0 CHECK (undone IN (0, 1))
) STRICT;
CREATE INDEX edit_history_asset ON edit_history (asset_id, id);
CREATE INDEX edit_history_command ON edit_history (command_id) WHERE command_id IS NOT NULL;
CREATE INDEX edit_history_user ON edit_history (user_id) WHERE user_id IS NOT NULL;

-- The tables of imported looks as `Cube::to_bytes` writes them, kept while a preset or a history uses them.
CREATE TABLE luts (
    sha256 TEXT PRIMARY KEY CHECK (length(sha256) = 64 AND sha256 NOT GLOB '*[^0-9a-f]*'),
    content BLOB NOT NULL
) STRICT;

CREATE TABLE edit_history_luts (
    entry_id INTEGER NOT NULL REFERENCES edit_history (id) ON DELETE CASCADE,
    sha256 TEXT NOT NULL REFERENCES luts (sha256),
    PRIMARY KEY (entry_id, sha256)
) STRICT, WITHOUT ROWID;
CREATE INDEX edit_history_luts_lut ON edit_history_luts (sha256);

-- Light and colour under a name. `notes` lists what the file it came from sets beyond that.
CREATE TABLE presets (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    group_name TEXT,
    adjustments TEXT NOT NULL CHECK (json_valid(adjustments)),
    notes TEXT NOT NULL CHECK (json_type(notes) = 'array'),
    lut_sha256 TEXT REFERENCES luts (sha256),
    created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX presets_user ON presets (user_id, name);
CREATE INDEX presets_lut ON presets (lut_sha256) WHERE lut_sha256 IS NOT NULL;

-- What is still known: each command says what it replaced, and the next one, or the edit there is, what it made.
WITH known AS (
    SELECT r.asset_id, r.command_id, c.user_id, c.kind, c.applied_at, r.seq, r.settings AS before,
        row_number() OVER photo = 1 AS first,
        iif(lead(r.seq) OVER photo IS NULL, e.settings, lead(r.settings) OVER photo) AS after
    FROM replaced_edits r JOIN commands c ON c.id = r.command_id LEFT JOIN edits e ON e.asset_id = r.asset_id
    WINDOW photo AS (PARTITION BY r.asset_id ORDER BY r.seq)
)
INSERT INTO edit_history (asset_id, command_id, user_id, created_at, action, settings)
SELECT asset_id, command_id, user_id, at, action, settings FROM (
    SELECT asset_id, NULL AS command_id, NULL AS user_id, applied_at AS at, 'edited' AS action, before AS settings,
        seq, 0 AS part
    FROM known WHERE first AND before IS NOT NULL
    UNION ALL
    SELECT asset_id, command_id, user_id, applied_at,
        CASE WHEN after IS NULL THEN 'reset' WHEN kind = 'turnPhotos' THEN 'turned' ELSE 'edited' END, after, seq, 1
    FROM known WHERE after IS NOT before
    UNION ALL
    SELECT asset_id, NULL, NULL, coalesce(rendered_at, unixepoch()), 'edited', settings, 0, 0
    FROM edits WHERE asset_id NOT IN (SELECT asset_id FROM replaced_edits)
) ORDER BY asset_id, seq, part;
DROP TABLE replaced_edits;
