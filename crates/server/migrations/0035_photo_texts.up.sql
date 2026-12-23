-- What is written in each photo, by the models that read it. A row of other models counts as missing.
CREATE TABLE photo_texts (
    -- Names the row in the index, whatever else becomes of the table.
    id INTEGER PRIMARY KEY,
    asset_id TEXT NOT NULL UNIQUE REFERENCES assets (id),
    model TEXT NOT NULL CHECK (length(model) BETWEEN 1 AND 100),
    -- The lines as they are read, a JSON list, empty when there are none; NULL when the photo could not be read.
    lines TEXT CHECK (json_valid(lines)),
    -- Their words as a search compares them, and what some of them make together, such as the groups of a number; NULL
    -- without any.
    words TEXT,
    joined TEXT,
    created_at INTEGER NOT NULL,
    CHECK ((words IS NULL) = (joined IS NULL))
) STRICT;

-- The words are folded before they get here, so nothing but the spaces between them matters. Triggers keep the index
-- with the table, whoever writes to it.
CREATE VIRTUAL TABLE photo_words USING fts5 (
    words, joined, content = 'photo_texts', content_rowid = 'id', columnsize = 0,
    tokenize = 'unicode61 remove_diacritics 0'
);
CREATE TRIGGER photo_texts_added AFTER INSERT ON photo_texts WHEN new.words IS NOT NULL BEGIN
    INSERT INTO photo_words (rowid, words, joined) VALUES (new.id, new.words, new.joined);
END;
CREATE TRIGGER photo_texts_removed AFTER DELETE ON photo_texts WHEN old.words IS NOT NULL BEGIN
    INSERT INTO photo_words (photo_words, rowid, words, joined) VALUES ('delete', old.id, old.words, old.joined);
END;
CREATE TRIGGER photo_texts_changed BEFORE UPDATE OF id, words, joined ON photo_texts BEGIN
    SELECT raise(ABORT, 'a text is replaced, not changed');
END;

ALTER TABLE settings ADD COLUMN text_recognition_enabled INTEGER NOT NULL DEFAULT 1
    CHECK (text_recognition_enabled IN (0, 1));
