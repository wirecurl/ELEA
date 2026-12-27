-- The assets a user keeps out of their own sight, which others see as before. A row lasts as long as the asset is
-- hidden, and at `seq` it tells the user's clients that the asset is gone. `command_id` is the command that hid it, or
-- that hid the asset it follows: its undo takes these back.
CREATE TABLE hidden_assets (
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    asset_id TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    command_id TEXT NOT NULL,
    hidden_at INTEGER NOT NULL,
    seq INTEGER NOT NULL,
    PRIMARY KEY (user_id, asset_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX hidden_assets_asset ON hidden_assets (asset_id);

-- What a user hides no more, so that at `seq` their clients get the asset again, which itself did not change.
CREATE TABLE unhidden_assets (
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    asset_id TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, asset_id)
) STRICT, WITHOUT ROWID;
CREATE INDEX unhidden_assets_asset ON unhidden_assets (asset_id);
CREATE INDEX unhidden_assets_created ON unhidden_assets (created_at);

-- The key with which a device opens its user's hidden assets instead of the password. It keeps the key behind the
-- user's fingerprint, the server a hash of it.
CREATE TABLE hidden_keys (
    device_id TEXT PRIMARY KEY REFERENCES devices (id) ON DELETE CASCADE,
    key_hash BLOB NOT NULL,
    created_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
