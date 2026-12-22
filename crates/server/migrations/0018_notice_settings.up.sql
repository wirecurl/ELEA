-- The kinds of notice a user turned off; every other kind is on.
CREATE TABLE notices_off (
    user_id TEXT NOT NULL REFERENCES users (id),
    kind TEXT NOT NULL,
    PRIMARY KEY (user_id, kind)
) STRICT, WITHOUT ROWID;
