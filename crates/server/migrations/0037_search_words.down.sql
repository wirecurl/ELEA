DROP TRIGGER photo_texts_added;
DROP TRIGGER photo_texts_removed;
DROP TRIGGER resources_words_added;
DROP TRIGGER resources_words_removed;
DROP TRIGGER resources_words_changed;
DROP TRIGGER assets_words_added;
DROP TRIGGER assets_words_changed;
DROP TABLE asset_words;
DROP TABLE search_index;
DROP VIEW file_words;

CREATE VIRTUAL TABLE photo_words USING fts5 (
    words, joined, content = 'photo_texts', content_rowid = 'id', columnsize = 0,
    tokenize = 'unicode61 remove_diacritics 0'
);
INSERT INTO photo_words (photo_words) VALUES ('rebuild');
CREATE TRIGGER photo_texts_added AFTER INSERT ON photo_texts WHEN new.words IS NOT NULL BEGIN
    INSERT INTO photo_words (rowid, words, joined) VALUES (new.id, new.words, new.joined);
END;
CREATE TRIGGER photo_texts_removed AFTER DELETE ON photo_texts WHEN old.words IS NOT NULL BEGIN
    INSERT INTO photo_words (photo_words, rowid, words, joined) VALUES ('delete', old.id, old.words, old.joined);
END;
