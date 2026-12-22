-- Originals by content. The file is `originals/<2 hex>/<2 hex>/<sha256>`; a row exists only once its file is in place.
CREATE TABLE blobs (
    sha256 TEXT PRIMARY KEY CHECK (length(sha256) = 64 AND sha256 NOT GLOB '*[^0-9a-f]*'),
    size INTEGER NOT NULL CHECK (size >= 0),
    created_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

-- What a user sees as one item. Invisible until `primary_resource_id` is set.
-- Capture time: wall-clock seconds as if UTC plus nanoseconds, the UTC offset when known, and where it came from.
CREATE TABLE assets (
    id TEXT PRIMARY KEY,
    library_id TEXT NOT NULL REFERENCES libraries (id),
    contributor_id TEXT NOT NULL REFERENCES users (id),
    kind TEXT NOT NULL CHECK (kind IN ('image', 'video')),
    captured_local INTEGER,
    captured_nanos INTEGER CHECK (captured_nanos BETWEEN 0 AND 999999999),
    captured_offset INTEGER CHECK (captured_offset BETWEEN -93600 AND 93600),
    capture_source TEXT CHECK (capture_source IN ('offset', 'gps', 'local', 'client')),
    width INTEGER CHECK (width > 0),
    height INTEGER CHECK (height > 0),
    duration_ms INTEGER CHECK (duration_ms >= 0),
    camera_photo INTEGER NOT NULL CHECK (camera_photo IN (0, 1)),
    favourite INTEGER NOT NULL DEFAULT 0 CHECK (favourite IN (0, 1)),
    archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    caption TEXT,
    trashed_at INTEGER,
    trashed_by TEXT REFERENCES users (id),
    primary_resource_id TEXT REFERENCES resources (id),
    display TEXT NOT NULL DEFAULT 'processed' CHECK (display IN ('processed', 'raw')),
    burst_id TEXT,
    stack_id TEXT REFERENCES stacks (id),
    thumbhash BLOB,
    phash INTEGER,
    created_at INTEGER NOT NULL,
    seq INTEGER NOT NULL,
    CHECK ((trashed_at IS NULL) = (trashed_by IS NULL)),
    CHECK ((captured_local IS NULL) = (capture_source IS NULL)),
    CHECK ((captured_local IS NULL) = (captured_nanos IS NULL)),
    CHECK (captured_offset IS NULL OR captured_local IS NOT NULL)
) STRICT;
CREATE INDEX assets_library ON assets (library_id);
CREATE INDEX assets_contributor ON assets (contributor_id);
CREATE INDEX assets_burst ON assets (library_id, burst_id) WHERE burst_id IS NOT NULL;
CREATE INDEX assets_stack ON assets (stack_id) WHERE stack_id IS NOT NULL;

-- The files behind an asset. Metadata is exiftool's JSON object, kept raw so a better parser can rerun; media
-- resources carry it with the version of the parser that filled the columns after it.
CREATE TABLE resources (
    id TEXT PRIMARY KEY,
    asset_id TEXT NOT NULL REFERENCES assets (id),
    blob_sha256 TEXT NOT NULL REFERENCES blobs (sha256),
    role TEXT NOT NULL CHECK (role IN (
        'photo', 'video', 'audio', 'alternate_photo', 'full_size_photo', 'full_size_video', 'paired_video',
        'full_size_paired_video', 'adjustment_data', 'adjustment_base_photo', 'adjustment_base_video',
        'adjustment_base_paired_video', 'photo_proxy', 'sidecar'
    )),
    original_filename TEXT,
    client_created_at INTEGER,
    camera_report INTEGER CHECK (camera_report IN (0, 1)),
    metadata TEXT,
    metadata_version INTEGER,
    kind TEXT CHECK (kind IN ('image', 'video')),
    mime_type TEXT,
    width INTEGER CHECK (width > 0),
    height INTEGER CHECK (height > 0),
    duration_ms INTEGER CHECK (duration_ms >= 0),
    captured_local INTEGER,
    captured_nanos INTEGER CHECK (captured_nanos BETWEEN 0 AND 999999999),
    captured_offset INTEGER CHECK (captured_offset BETWEEN -93600 AND 93600),
    capture_source TEXT CHECK (capture_source IN ('offset', 'gps', 'local')),
    camera_make TEXT,
    camera_model TEXT,
    camera_serial TEXT,
    image_number TEXT,
    image_unique_id TEXT,
    content_id TEXT,
    burst_id TEXT,
    camera_raw INTEGER NOT NULL DEFAULT 0 CHECK (camera_raw IN (0, 1)),
    created_at INTEGER NOT NULL,
    UNIQUE (asset_id, blob_sha256),
    CHECK ((metadata IS NULL) = (metadata_version IS NULL)),
    CHECK ((metadata IS NULL) = (kind IS NULL)),
    CHECK ((captured_local IS NULL) = (capture_source IS NULL)),
    CHECK ((captured_local IS NULL) = (captured_nanos IS NULL))
) STRICT;
CREATE INDEX resources_blob ON resources (blob_sha256);
CREATE INDEX resources_content_id ON resources (content_id) WHERE content_id IS NOT NULL;
CREATE INDEX resources_capture ON resources (captured_local) WHERE captured_local IS NOT NULL;

-- Other names an asset is known by: (device, local id), a cloud id per user, an Immich id per Immich source.
CREATE TABLE asset_keys (
    kind TEXT NOT NULL CHECK (kind IN ('device_local', 'cloud', 'immich')),
    scope TEXT NOT NULL,
    key TEXT NOT NULL,
    asset_id TEXT NOT NULL REFERENCES assets (id),
    created_at INTEGER NOT NULL,
    PRIMARY KEY (kind, scope, key)
) STRICT, WITHOUT ROWID;
CREATE INDEX asset_keys_asset ON asset_keys (asset_id);

-- Separate exposures shown as one: bursts are stacked automatically by the camera's burst id.
CREATE TABLE stacks (
    id TEXT PRIMARY KEY,
    library_id TEXT NOT NULL REFERENCES libraries (id),
    kind TEXT NOT NULL CHECK (kind IN ('burst', 'bracket')),
    burst_id TEXT,
    key_asset_id TEXT NOT NULL REFERENCES assets (id),
    created_at INTEGER NOT NULL,
    seq INTEGER NOT NULL,
    CHECK ((kind = 'burst') = (burst_id IS NOT NULL))
) STRICT;
CREATE UNIQUE INDEX stacks_burst ON stacks (library_id, burst_id) WHERE burst_id IS NOT NULL;

-- Rules that put a member's new assets into the shared library; a start date is a local capture date.
CREATE TABLE contribution_rules (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users (id),
    start_date TEXT CHECK (start_date GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    camera_only INTEGER NOT NULL CHECK (camera_only IN (0, 1)),
    created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX contribution_rules_user ON contribution_rules (user_id);

-- Pending invitations into the shared library; answering one deletes it.
CREATE TABLE library_invitations (
    id TEXT PRIMARY KEY,
    library_id TEXT NOT NULL REFERENCES libraries (id),
    user_id TEXT NOT NULL REFERENCES users (id),
    invited_by TEXT NOT NULL REFERENCES users (id),
    created_at INTEGER NOT NULL,
    UNIQUE (library_id, user_id)
) STRICT;
CREATE INDEX library_invitations_user ON library_invitations (user_id);

-- What left a library, for the tombstones of sync. No foreign keys: the library or asset may be gone by then.
CREATE TABLE asset_departures (
    asset_id TEXT NOT NULL,
    library_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX asset_departures_seq ON asset_departures (seq);

CREATE TABLE member_departures (
    library_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX member_departures_seq ON member_departures (seq);
