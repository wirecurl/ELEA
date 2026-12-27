DELETE FROM pins WHERE pin ->> 'kind' = 'trip';
ALTER TABLE users DROP COLUMN trips_found_at;
ALTER TABLE users DROP COLUMN trips_seq;
DROP TABLE trips;
