CREATE TEMP TABLE resized AS
WITH told AS (
    SELECT r.id, r.asset_id, r.width AS photo_width, r.height AS photo_height,
        '[' || replace(r.metadata ->> '$."Composite:ImageSize"', ' ', ',') || ']' AS size,
        ifnull(
            r.metadata ->> '$."IFD0:Orientation"',
            (SELECT value FROM json_each(r.metadata) WHERE key LIKE '%:Orientation' LIMIT 1)
        ) IN (5, 6, 7, 8) AS is_turned
    FROM resources r
    WHERE r.camera_raw = 1
        AND EXISTS (SELECT 1 FROM json_each(r.metadata) WHERE key LIKE '%:DefaultCropSize')
), stored AS (
    SELECT id, asset_id, photo_width, photo_height,
        iif(is_turned, size ->> 1, size ->> 0) AS width, iif(is_turned, size ->> 0, size ->> 1) AS height
    FROM told
)
SELECT id, asset_id, width, height FROM stored
WHERE width IS NOT NULL AND height IS NOT NULL AND (width, height) IS NOT (photo_width, photo_height);

UPDATE resources SET width = s.width, height = s.height FROM resized s WHERE s.id = resources.id;
UPDATE assets AS a SET seq = (SELECT value + 1 FROM sequence), (width, height) = (
    SELECT r.width, r.height FROM resources r WHERE r.asset_id = a.id
    ORDER BY r.metadata IS NULL,
        CASE
            WHEN a.display = 'raw' AND r.camera_raw = 1 AND r.role IN ('photo', 'alternate_photo') THEN 0
            WHEN r.camera_raw = 0 AND r.kind = a.kind AND r.role IN ('full_size_photo', 'full_size_video') THEN 1
            WHEN r.camera_raw = 0 AND r.kind = a.kind AND r.role IN ('photo', 'video') THEN 2
            WHEN r.id = a.primary_resource_id THEN 3
            ELSE 4
        END,
        r.id DESC
    LIMIT 1
)
WHERE a.id IN (SELECT asset_id FROM resized);
DELETE FROM duplicate_checks WHERE asset_id IN (SELECT asset_id FROM resized);
UPDATE sequence SET value = value + 1 WHERE EXISTS (SELECT 1 FROM resized);
DROP TABLE resized;
