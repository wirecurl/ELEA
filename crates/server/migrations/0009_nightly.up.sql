-- The local date of the last night whose nightly jobs were queued, so a restart neither repeats nor skips one.
CREATE TABLE nightly (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    last_night TEXT CHECK (last_night GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]')
) STRICT;
INSERT INTO nightly (id) VALUES (1);
