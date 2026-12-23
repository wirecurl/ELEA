-- The words a search finds an asset by, folded as `words_of` does. Triggers keep a row for every asset, whoever writes
-- to the tables the words are from, and the full-text index with the rows.
CREATE TABLE asset_words (
    -- Names the row in the index, whatever else becomes of the table.
    id INTEGER PRIMARY KEY,
    asset_id TEXT NOT NULL UNIQUE REFERENCES assets (id) ON DELETE CASCADE,
    -- What is written in the photo, as in `photo_texts`.
    words TEXT,
    joined TEXT,
    caption TEXT,
    names TEXT,
    camera TEXT
) STRICT;

-- The names and cameras of the files a user knows an asset by, not of what an app keeps beside them.
CREATE VIEW file_words AS
SELECT asset_id, group_concat(DISTINCT words_of(original_filename)) AS names,
    group_concat(DISTINCT words_of(concat_ws(' ', camera_make, camera_model))) AS camera
FROM resources WHERE role IN ('photo', 'video', 'alternate_photo') GROUP BY asset_id;

INSERT INTO asset_words (asset_id, words, joined, caption, names, camera)
SELECT a.id, t.words, t.joined, words_of(a.caption), f.names, f.camera FROM assets a
LEFT JOIN photo_texts t ON t.asset_id = a.id LEFT JOIN file_words f ON f.asset_id = a.id;

DROP TRIGGER photo_texts_added;
DROP TRIGGER photo_texts_removed;
DROP TABLE photo_words;
CREATE VIRTUAL TABLE search_index USING fts5 (
    words, joined, caption, names, camera, content = 'asset_words', content_rowid = 'id', columnsize = 0,
    tokenize = 'unicode61 remove_diacritics 0'
);
INSERT INTO search_index (search_index) VALUES ('rebuild');

CREATE TRIGGER asset_words_added AFTER INSERT ON asset_words BEGIN
    INSERT INTO search_index (rowid, words, joined, caption, names, camera)
    VALUES (new.id, new.words, new.joined, new.caption, new.names, new.camera);
END;
CREATE TRIGGER asset_words_removed AFTER DELETE ON asset_words BEGIN
    INSERT INTO search_index (search_index, rowid, words, joined, caption, names, camera)
    VALUES ('delete', old.id, old.words, old.joined, old.caption, old.names, old.camera);
END;
CREATE TRIGGER asset_words_changed AFTER UPDATE ON asset_words
WHEN (old.words, old.joined, old.caption, old.names, old.camera)
    IS NOT (new.words, new.joined, new.caption, new.names, new.camera) BEGIN
    INSERT INTO search_index (search_index, rowid, words, joined, caption, names, camera)
    VALUES ('delete', old.id, old.words, old.joined, old.caption, old.names, old.camera);
    INSERT INTO search_index (rowid, words, joined, caption, names, camera)
    VALUES (new.id, new.words, new.joined, new.caption, new.names, new.camera);
END;

CREATE TRIGGER assets_words_added AFTER INSERT ON assets BEGIN
    INSERT INTO asset_words (asset_id, caption) VALUES (new.id, words_of(new.caption));
END;
CREATE TRIGGER assets_words_changed AFTER UPDATE OF caption ON assets WHEN old.caption IS NOT new.caption BEGIN
    UPDATE asset_words SET caption = words_of(new.caption) WHERE asset_id = new.id;
END;
CREATE TRIGGER resources_words_added AFTER INSERT ON resources BEGIN
    UPDATE asset_words SET (names, camera) = (SELECT names, camera FROM file_words WHERE asset_id = new.asset_id)
    WHERE asset_id = new.asset_id;
END;
CREATE TRIGGER resources_words_removed AFTER DELETE ON resources BEGIN
    UPDATE asset_words SET (names, camera) = (SELECT names, camera FROM file_words WHERE asset_id = old.asset_id)
    WHERE asset_id = old.asset_id;
END;
CREATE TRIGGER resources_words_changed
AFTER UPDATE OF asset_id, role, original_filename, camera_make, camera_model ON resources BEGIN
    UPDATE asset_words SET (names, camera) =
        (SELECT names, camera FROM file_words WHERE asset_id = asset_words.asset_id)
    WHERE asset_id IN (old.asset_id, new.asset_id);
END;
CREATE TRIGGER photo_texts_added AFTER INSERT ON photo_texts WHEN new.words IS NOT NULL BEGIN
    UPDATE asset_words SET words = new.words, joined = new.joined WHERE asset_id = new.asset_id;
END;
CREATE TRIGGER photo_texts_removed AFTER DELETE ON photo_texts WHEN old.words IS NOT NULL BEGIN
    UPDATE asset_words SET words = NULL, joined = NULL WHERE asset_id = old.asset_id;
END;
