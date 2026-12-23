-- The library the client asked for when it created the upload; NULL leaves it to the contribution rules.
ALTER TABLE uploads ADD COLUMN library TEXT CHECK (library IN ('personal', 'shared'));
