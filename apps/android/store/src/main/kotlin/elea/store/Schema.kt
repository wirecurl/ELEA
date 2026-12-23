package elea.store

/**
 * The schema in steps; never change one that shipped, add another.
 *
 * Assets have a key of the store's own, which everything above the store uses, so that photos on the phone that the
 * server does not have can join the timeline later. `generation` tells the rows a resync brought from those it left
 * out. An album entry may arrive before its asset, so it refers to it by id only. Of the fields a user changes, among
 * them the library, assets keep what the server said (`server_…`) and what is shown: that with the queued changes on top.
 * Albums and their entries are only what the server said; whoever reads them puts the changes on top.
 */
internal val MIGRATIONS =
    listOf(
        """
        CREATE TABLE sync_state (
            cursor TEXT,
            generation INTEGER NOT NULL,
            resyncing INTEGER NOT NULL,
            complete INTEGER NOT NULL
        ) STRICT;
        INSERT INTO sync_state VALUES (NULL, 0, 0, 0);

        CREATE TABLE users (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            generation INTEGER NOT NULL
        ) STRICT;

        CREATE TABLE libraries (
            id TEXT PRIMARY KEY,
            kind TEXT NOT NULL,
            name TEXT,
            generation INTEGER NOT NULL
        ) STRICT;

        CREATE TABLE library_members (
            library_id TEXT NOT NULL REFERENCES libraries (id) ON DELETE CASCADE,
            position INTEGER NOT NULL,
            user_id TEXT NOT NULL,
            PRIMARY KEY (library_id, position)
        ) STRICT, WITHOUT ROWID;

        CREATE TABLE stacks (
            id TEXT PRIMARY KEY,
            library_id TEXT NOT NULL,
            kind TEXT NOT NULL,
            key_asset_id TEXT NOT NULL,
            generation INTEGER NOT NULL
        ) STRICT;

        CREATE TABLE assets (
            key INTEGER PRIMARY KEY,
            id TEXT NOT NULL UNIQUE,
            library_id TEXT NOT NULL,
            contributor_id TEXT NOT NULL,
            is_video INTEGER NOT NULL,
            taken_at INTEGER NOT NULL,
            offset_seconds INTEGER,
            capture_source TEXT,
            created_at INTEGER NOT NULL,
            width INTEGER,
            height INTEGER,
            duration_ms INTEGER,
            caption TEXT,
            display TEXT NOT NULL,
            thumbhash BLOB,
            stack_id TEXT,
            primary_resource_id TEXT NOT NULL,
            place_id INTEGER,
            city TEXT,
            region TEXT,
            country_code TEXT,
            latitude REAL,
            longitude REAL,
            server_favourite INTEGER NOT NULL,
            server_archived INTEGER NOT NULL,
            server_trashed INTEGER NOT NULL,
            favourite INTEGER NOT NULL DEFAULT 0,
            archived INTEGER NOT NULL DEFAULT 0,
            trashed INTEGER NOT NULL DEFAULT 0,
            trashed_at INTEGER,
            trashed_by TEXT,
            generation INTEGER NOT NULL
        ) STRICT;
        CREATE INDEX assets_by_time ON assets (taken_at DESC, id DESC);
        CREATE INDEX assets_by_stack ON assets (stack_id) WHERE stack_id IS NOT NULL;

        CREATE TABLE resources (
            id TEXT PRIMARY KEY,
            asset_key INTEGER NOT NULL REFERENCES assets (key) ON DELETE CASCADE,
            role TEXT NOT NULL,
            sha256 BLOB NOT NULL,
            size INTEGER NOT NULL,
            camera_raw INTEGER NOT NULL,
            mime_type TEXT,
            original_filename TEXT,
            width INTEGER,
            height INTEGER
        ) STRICT;
        CREATE INDEX resources_by_asset ON resources (asset_key);
        CREATE INDEX resources_by_hash ON resources (sha256);

        CREATE TABLE albums (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            generation INTEGER NOT NULL
        ) STRICT;

        CREATE TABLE album_assets (
            album_id TEXT NOT NULL,
            asset_id TEXT NOT NULL,
            added_at INTEGER NOT NULL,
            generation INTEGER NOT NULL,
            PRIMARY KEY (album_id, asset_id)
        ) STRICT, WITHOUT ROWID;
        CREATE INDEX album_assets_by_asset ON album_assets (asset_id);

        CREATE TABLE changes (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            command_id TEXT NOT NULL,
            field TEXT NOT NULL,
            value INTEGER NOT NULL,
            sent_before_sync INTEGER
        ) STRICT;

        CREATE TABLE change_assets (
            asset_id TEXT NOT NULL,
            change_id INTEGER NOT NULL REFERENCES changes (id) ON DELETE CASCADE,
            PRIMARY KEY (asset_id, change_id)
        ) STRICT, WITHOUT ROWID;
        CREATE INDEX change_assets_by_change ON change_assets (change_id)
        """,
        """
        ALTER TABLE changes ADD COLUMN album_id TEXT;
        ALTER TABLE changes ADD COLUMN name TEXT;
        ALTER TABLE changes ADD COLUMN made_at INTEGER
        """,
        """
        CREATE TABLE searches (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            text TEXT NOT NULL UNIQUE COLLATE NOCASE
        ) STRICT
        """,
        """
        ALTER TABLE assets ADD COLUMN server_library_id TEXT NOT NULL DEFAULT '';
        UPDATE assets SET server_library_id = library_id
        """,
    )
