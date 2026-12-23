-- The asset the owner of an album chose to show for it; the album goes on without a choice once that is deleted.
ALTER TABLE albums ADD COLUMN cover_id TEXT REFERENCES assets (id) ON DELETE SET NULL;
