ALTER TABLE users DROP COLUMN guest_files_seq;
DROP TABLE guest_notices;
DROP TABLE guest_files;
DROP TABLE guest_batches;
ALTER TABLE assets DROP COLUMN guest_name;
-- Without its access a link that shows nothing would show the album.
DELETE FROM album_links WHERE access = 'add';
ALTER TABLE album_links DROP COLUMN access;
ALTER TABLE settings DROP COLUMN guests_may_add;
