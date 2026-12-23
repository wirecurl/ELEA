-- The criteria of a smart album, as JSON with the version of its format; none in an album filled by hand.
ALTER TABLE albums ADD COLUMN rule TEXT CHECK (rule IS NULL OR json_valid(rule));

-- Who took over from a person that was merged into another, so criteria that name the first go on with the second.
CREATE TABLE person_successors (
    person_id TEXT PRIMARY KEY,
    successor_id TEXT NOT NULL,
    CHECK (person_id <> successor_id)
) STRICT, WITHOUT ROWID;
