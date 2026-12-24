-- The entries of the navigation a user hid; every other entry is shown.
CREATE TABLE navigation_hidden (
    user_id TEXT NOT NULL REFERENCES users (id),
    entry TEXT NOT NULL,
    PRIMARY KEY (user_id, entry)
) STRICT, WITHOUT ROWID;
