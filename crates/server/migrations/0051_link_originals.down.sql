-- A server from before gives the originals by every link that allows downloads.
UPDATE album_links SET allow_downloads = 0 WHERE originals = 0;
ALTER TABLE album_links DROP COLUMN originals;
