CREATE TABLE nightly (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    last_night TEXT CHECK (last_night GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]')
) STRICT;
INSERT INTO nightly (id, last_night) SELECT 1, last_day FROM schedules WHERE name = 'snapshots';
DROP TABLE schedules;
