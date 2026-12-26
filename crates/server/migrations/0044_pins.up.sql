-- What a user pinned to the top of their collections, as JSON in the form of the API, lowest `position` first. What went
-- out of the user's sight stays and shows again with it; only an album that is deleted takes its pins along.
CREATE TABLE pins (
    user_id TEXT NOT NULL REFERENCES users (id),
    pin TEXT NOT NULL CHECK (json_valid(pin)),
    position INTEGER NOT NULL,
    PRIMARY KEY (user_id, pin)
) STRICT, WITHOUT ROWID;
ALTER TABLE users ADD COLUMN pins_seq INTEGER NOT NULL DEFAULT 0;
