-- What a place is called in German; both are null when neither city nor region has another name there.
ALTER TABLE places ADD COLUMN city_de TEXT;
ALTER TABLE places ADD COLUMN region_de TEXT;
-- Looks up every asset again, which fills them.
UPDATE place_dataset SET version = NULL;
