-- The look or preset in the light and colour of an edit and what they were without it, as JSON. An edit from before
-- this has none: all its settings count as made by hand.
ALTER TABLE edits ADD COLUMN style TEXT CHECK (json_valid(style));
ALTER TABLE edit_history ADD COLUMN style TEXT CHECK (json_valid(style));
