-- Clients hold what the edits showed until the assets change.
UPDATE sequence SET value = value + 1 WHERE EXISTS (SELECT 1 FROM edits);
UPDATE assets SET seq = (SELECT value FROM sequence) WHERE id IN (SELECT asset_id FROM edits);
DROP TABLE replaced_edits;
DROP TABLE edits;
