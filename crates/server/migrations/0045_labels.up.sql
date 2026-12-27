-- The stars of an asset: as a member of its library chose them, else as the first of its files to have some says. 0 is
-- none, which only somebody can have chosen. A table of its own as `asset_traits`.
CREATE TABLE asset_ratings (
    asset_id TEXT PRIMARY KEY REFERENCES assets (id) ON DELETE CASCADE,
    rating INTEGER NOT NULL CHECK (rating BETWEEN 0 AND 5),
    chosen INTEGER NOT NULL CHECK (chosen IN (0, 1)),
    CHECK (rating > 0 OR chosen = 1)
) STRICT, WITHOUT ROWID;

-- The keywords of an asset, from its files and from the members of its library. `key` is what they are compared by, `name`
-- how the asset got it first. One somebody took away stays with `belongs` 0, so that no file brings it back.
CREATE TABLE asset_keywords (
    asset_id TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    key TEXT NOT NULL,
    name TEXT NOT NULL,
    belongs INTEGER NOT NULL CHECK (belongs IN (0, 1)),
    PRIMARY KEY (asset_id, key)
) STRICT, WITHOUT ROWID;
CREATE INDEX asset_keywords_key ON asset_keywords (key, asset_id);

-- The assets from before, whose files nobody asked for either yet.
CREATE TABLE asset_labels_pending (
    asset_id TEXT PRIMARY KEY REFERENCES assets (id) ON DELETE CASCADE
) STRICT, WITHOUT ROWID;
INSERT INTO asset_labels_pending (asset_id) SELECT id FROM assets;

-- Stars as Immich has them and as the import last set them; NULL without any, and where it never set them.
ALTER TABLE immich_assets ADD COLUMN rating INTEGER;
ALTER TABLE immich_applied ADD COLUMN rating INTEGER;

-- A search finds keywords as it does captions, so they share a column of the index.
CREATE VIEW said_words AS
SELECT a.id AS asset_id, words_of(concat_ws(char(10), a.caption, (
    SELECT group_concat(k.name, char(10)) FROM asset_keywords k WHERE k.asset_id = a.id AND k.belongs = 1
))) AS words FROM assets a;

DROP TRIGGER assets_words_changed;
CREATE TRIGGER assets_words_changed AFTER UPDATE OF caption ON assets WHEN old.caption IS NOT new.caption BEGIN
    UPDATE asset_words SET caption = (SELECT words FROM said_words WHERE asset_id = new.id) WHERE asset_id = new.id;
END;
CREATE TRIGGER asset_keywords_added AFTER INSERT ON asset_keywords WHEN new.belongs = 1 BEGIN
    UPDATE asset_words SET caption = (SELECT words FROM said_words WHERE asset_id = new.asset_id)
    WHERE asset_id = new.asset_id;
END;
CREATE TRIGGER asset_keywords_removed AFTER DELETE ON asset_keywords WHEN old.belongs = 1 BEGIN
    UPDATE asset_words SET caption = (SELECT words FROM said_words WHERE asset_id = old.asset_id)
    WHERE asset_id = old.asset_id;
END;
CREATE TRIGGER asset_keywords_changed AFTER UPDATE OF name, belongs ON asset_keywords BEGIN
    UPDATE asset_words SET caption = (SELECT words FROM said_words WHERE asset_id = new.asset_id)
    WHERE asset_id = new.asset_id;
END;
