-- Whether what a link lets visitors download is the originals, with the place and all else their files tell, or copies
-- without. Links from before gave the originals and go on doing so.
ALTER TABLE album_links ADD COLUMN originals INTEGER NOT NULL DEFAULT 0 CHECK (originals IN (0, 1));
UPDATE album_links SET originals = allow_downloads;
