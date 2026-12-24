-- Lists what was added last without going through whole libraries.
CREATE INDEX assets_added ON assets (created_at, id);
