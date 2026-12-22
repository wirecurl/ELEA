-- When what a user sees outside the sync last changed, so event streams move for it: the invitations a user received,
-- and the invitations and duplicate suggestions of a library, which count for its members.
ALTER TABLE users ADD COLUMN invitations_seq INTEGER NOT NULL DEFAULT 0;
ALTER TABLE libraries ADD COLUMN invitations_seq INTEGER NOT NULL DEFAULT 0;
ALTER TABLE libraries ADD COLUMN duplicates_seq INTEGER NOT NULL DEFAULT 0;
