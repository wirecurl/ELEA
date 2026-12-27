-- A server from before would show everybody what they hid. So this refuses while anything in a library of theirs is
-- hidden, rather than reveal it or change the photos. SQLite names a failed CHECK constraint in its error, so the name
-- says why.
CREATE TEMP TABLE still_hidden (
    count INTEGER NOT NULL
        CONSTRAINT "some users have hidden photos; each must unhide theirs before this downgrade" CHECK (count = 0)
) STRICT;
INSERT INTO still_hidden SELECT count(*) FROM hidden_assets h JOIN assets a ON a.id = h.asset_id
    JOIN library_members m ON m.library_id = a.library_id AND m.user_id = h.user_id;
DROP TABLE still_hidden;

DROP TABLE hidden_keys;
DROP TABLE unhidden_assets;
DROP TABLE hidden_assets;
