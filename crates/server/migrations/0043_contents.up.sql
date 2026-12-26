-- What a photo shows joins what an asset is, so all of a kind are listed the same way: a document, a receipt,
-- handwriting, an illustration or a QR code. These rows are what holds in the end; the tables below say why.
CREATE TEMP TABLE kept_traits AS SELECT trait, asset_id FROM asset_traits;
DROP TABLE asset_traits;
CREATE TABLE asset_traits (
    trait TEXT NOT NULL
        CHECK (trait IN ('selfie', 'panorama', 'screenshot', 'raw', 'live', 'taken_over', 'document', 'receipt',
            'handwriting', 'illustration', 'qr_code')),
    asset_id TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    PRIMARY KEY (trait, asset_id)
) STRICT, WITHOUT ROWID;
INSERT INTO asset_traits (trait, asset_id) SELECT trait, asset_id FROM kept_traits;
DROP TABLE kept_traits;
CREATE INDEX asset_traits_asset ON asset_traits (asset_id);

-- What the rule `model` found in a photo by its embedding. A row of another rule counts as missing.
CREATE TABLE photo_contents (
    asset_id TEXT PRIMARY KEY REFERENCES assets (id) ON DELETE CASCADE,
    model TEXT NOT NULL CHECK (length(model) BETWEEN 1 AND 100),
    document INTEGER NOT NULL CHECK (document IN (0, 1)),
    receipt INTEGER NOT NULL CHECK (receipt IN (0, 1)),
    handwriting INTEGER NOT NULL CHECK (handwriting IN (0, 1)),
    illustration INTEGER NOT NULL CHECK (illustration IN (0, 1))
) STRICT, WITHOUT ROWID;

-- What members of a photo's library say it shows or does not. It stands above every rule, also those to come.
CREATE TABLE content_choices (
    asset_id TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    content TEXT NOT NULL CHECK (content IN ('document', 'receipt', 'handwriting', 'illustration')),
    belongs INTEGER NOT NULL CHECK (belongs IN (0, 1)),
    PRIMARY KEY (asset_id, content)
) STRICT, WITHOUT ROWID;

-- The QR codes in a photo, as the reader `model` read them: a JSON list, empty when there are none; NULL when the
-- photo could not be read. A row of another reader counts as missing.
CREATE TABLE photo_codes (
    asset_id TEXT PRIMARY KEY REFERENCES assets (id) ON DELETE CASCADE,
    model TEXT NOT NULL CHECK (length(model) BETWEEN 1 AND 100),
    codes TEXT CHECK (json_valid(codes))
) STRICT;
