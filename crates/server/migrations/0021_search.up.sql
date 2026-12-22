-- The search embedding of each asset's thumbnail, by the model that made it: f16 values, little-endian, or NULL when
-- the model could not read the thumbnail. A row of another model counts as missing. `seq` comes from the server-wide
-- sequence, so the index in memory finds the rows written since it last looked.
CREATE TABLE embeddings (
    asset_id TEXT PRIMARY KEY REFERENCES assets (id),
    model TEXT NOT NULL CHECK (length(model) BETWEEN 1 AND 100),
    vector BLOB CHECK (vector IS NULL OR (length(vector) > 0 AND length(vector) % 2 = 0)),
    seq INTEGER NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX embeddings_model ON embeddings (model);
CREATE INDEX embeddings_seq ON embeddings (seq);

-- The index in memory also follows the assets that changed since it last looked.
CREATE INDEX assets_seq ON assets (seq);

ALTER TABLE settings ADD COLUMN smart_search_enabled INTEGER NOT NULL DEFAULT 1 CHECK (smart_search_enabled IN (0, 1));
