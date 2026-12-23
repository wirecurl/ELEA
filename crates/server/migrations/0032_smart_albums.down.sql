DROP TABLE person_successors;
-- Without its criteria a smart album would be an empty one that is still shared.
DELETE FROM album_links WHERE album_id IN (SELECT id FROM albums WHERE rule IS NOT NULL);
DELETE FROM albums WHERE rule IS NOT NULL;
ALTER TABLE albums DROP COLUMN rule;
