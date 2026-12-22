-- Resumable uploads: the facts the client gave when it created the upload and how many bytes arrived so far. The bytes
-- are in `uploads/<id>` beside the originals. A finished upload keeps its answer until it expires, so a client that
-- lost the answer can ask again.
CREATE TABLE uploads (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users (id),
    -- The app install that created it; NULL for a web session, whose uploads any session of the user may continue.
    device_id TEXT REFERENCES devices (id),
    role TEXT NOT NULL CHECK (role IN (
        'photo', 'video', 'audio', 'alternate_photo', 'full_size_photo', 'full_size_video', 'paired_video',
        'full_size_paired_video', 'adjustment_data', 'adjustment_base_photo', 'adjustment_base_video',
        'adjustment_base_paired_video', 'photo_proxy', 'sidecar'
    )),
    original_filename TEXT,
    client_created_at INTEGER,
    local_id TEXT,
    cloud_id TEXT,
    camera_photo INTEGER CHECK (camera_photo IN (0, 1)),
    received INTEGER NOT NULL CHECK (received >= 0),
    length INTEGER CHECK (length >= received),
    -- Set once the upload is finished; no foreign key, since it is only the answer to repeat.
    asset_id TEXT,
    outcome TEXT CHECK (outcome IN ('created', 'extended', 'already_present')),
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    CHECK ((asset_id IS NULL) = (outcome IS NULL))
) STRICT;
