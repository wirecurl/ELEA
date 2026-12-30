-- When what runs once a day is queued. `at` is empty for the time the operator set, and `last_day` the local date it was
-- last looked at for, so a restart neither repeats nor skips a day. Snapshots are turned on and off in the settings.
CREATE TABLE schedules (
    name TEXT PRIMARY KEY,
    enabled INTEGER CHECK (enabled IN (0, 1)),
    at TEXT CHECK (at GLOB '[0-2][0-9]:[0-5][0-9]'),
    last_day TEXT CHECK (last_day GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    CHECK ((enabled IS NULL) = (name = 'snapshots'))
) STRICT, WITHOUT ROWID;
INSERT INTO schedules (name, enabled, last_day)
SELECT value ->> 0, value ->> 1, last_night FROM nightly, json_each('[["snapshots", null], ["integrity", 1], ["immich", 1]]');
DROP TABLE nightly;
