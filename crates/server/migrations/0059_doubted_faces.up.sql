-- Faces the grouping gave a person that it looks at again: whether they still are that person. All it gave so far start
-- so, as it is stricter by now.
ALTER TABLE faces ADD COLUMN doubted INTEGER NOT NULL DEFAULT 0 CHECK (doubted IN (0, 1));
UPDATE faces SET doubted = 1 WHERE person_id IS NOT NULL AND by_hand = 0;
CREATE INDEX faces_doubted ON faces (person_id) WHERE doubted = 1 AND by_hand = 0 AND person_id IS NOT NULL;
