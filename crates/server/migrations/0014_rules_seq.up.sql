-- When the user's contribution rules last changed, so their other clients hear of it.
ALTER TABLE users ADD COLUMN rules_seq INTEGER NOT NULL DEFAULT 0;
