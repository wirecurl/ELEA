-- The files a user deleted for good, by hash, so their devices do not back them up again. It says that somebody had a
-- file, so it is the user's own: shown to nobody else, and gone with the account.
CREATE TABLE deleted_files (
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    sha256 TEXT NOT NULL CHECK (length(sha256) = 64 AND sha256 NOT GLOB '*[^0-9a-f]*'),
    deleted_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, sha256)
) STRICT, WITHOUT ROWID;
-- When a user last had their devices back up again what they deleted for good. Devices compare it with what they knew.
ALTER TABLE users ADD COLUMN deleted_files_forgotten_at INTEGER;

-- What the server knows about the backup of a device, from the first file it asked about or reported.
CREATE TABLE device_backups (
    device_id TEXT PRIMARY KEY REFERENCES devices (id) ON DELETE CASCADE,
    first_at INTEGER NOT NULL,
    last_at INTEGER NOT NULL CHECK (last_at >= first_at),
    -- On how many days it backed up, which with the two times says how regularly it does.
    active_days INTEGER NOT NULL CHECK (active_days > 0),
    -- As the device last reported them. Older apps report nothing.
    reported_at INTEGER,
    waiting INTEGER NOT NULL DEFAULT 0 CHECK (waiting >= 0),
    failed INTEGER NOT NULL DEFAULT 0 CHECK (failed >= 0),
    left_out INTEGER NOT NULL DEFAULT 0 CHECK (left_out >= 0),
    -- Since when its owner says that the device is no longer used.
    unused_since INTEGER
) STRICT, WITHOUT ROWID;
INSERT INTO device_backups (device_id, first_at, last_at, active_days)
    SELECT d.id, min(k.created_at), max(k.created_at), count(DISTINCT k.created_at / 86400)
    FROM asset_keys k JOIN devices d ON d.id = k.scope WHERE k.kind = 'device_local' GROUP BY d.id;

-- What needs somebody's attention for as long as it is so.
CREATE TABLE alerts (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL CHECK (kind IN ('space', 'snapshot', 'damage', 'silent_device')),
    -- Which one of the kind: the volume or the device, or empty.
    subject TEXT NOT NULL,
    -- Null means every admin.
    user_id TEXT REFERENCES users (id) ON DELETE CASCADE,
    -- How bad it is now, and how bad it was when people were told.
    level INTEGER NOT NULL,
    told_level INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    UNIQUE (kind, subject)
) STRICT;
CREATE TABLE alerts_seen (
    alert_id TEXT NOT NULL REFERENCES alerts (id) ON DELETE CASCADE,
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    seen_at INTEGER NOT NULL,
    PRIMARY KEY (alert_id, user_id)
) STRICT, WITHOUT ROWID;

-- Snapshots are due from here on.
ALTER TABLE settings ADD COLUMN snapshots_since INTEGER NOT NULL DEFAULT 0;
UPDATE settings SET snapshots_since = unixepoch();
