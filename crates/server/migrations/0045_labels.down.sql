DROP TRIGGER asset_keywords_added;
DROP TRIGGER asset_keywords_removed;
DROP TRIGGER asset_keywords_changed;
DROP TRIGGER assets_words_changed;
DROP VIEW said_words;
CREATE TRIGGER assets_words_changed AFTER UPDATE OF caption ON assets WHEN old.caption IS NOT new.caption BEGIN
    UPDATE asset_words SET caption = words_of(new.caption) WHERE asset_id = new.id;
END;
UPDATE asset_words SET caption = words_of((SELECT caption FROM assets WHERE id = asset_id))
WHERE asset_id IN (SELECT asset_id FROM asset_keywords WHERE belongs = 1);

-- A server from before cannot read a rule with stars or keywords. Without them it would show more, also to those the album
-- is shared with, so it asks for an album nobody has instead and shows nothing.
UPDATE albums SET rule = json_set(
    json_remove(rule, '$.rating', '$.keywords'),
    '$.version', iif(rule ->> 'collection' IS NULL, 1, 2),
    '$.albums', json_array('00000000-0000-0000-0000-000000000000')
) WHERE rule ->> 'version' = 3;

ALTER TABLE immich_applied DROP COLUMN rating;
ALTER TABLE immich_assets DROP COLUMN rating;
DROP TABLE asset_labels_pending;
DROP TABLE asset_keywords;
DROP TABLE asset_ratings;
