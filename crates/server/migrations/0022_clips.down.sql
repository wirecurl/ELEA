DROP INDEX resources_clip_pending;
ALTER TABLE resources DROP COLUMN clip_pending;
ALTER TABLE resources DROP COLUMN clip_length;
ALTER TABLE resources DROP COLUMN clip_offset;
