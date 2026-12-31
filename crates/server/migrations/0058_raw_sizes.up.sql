-- A RAW has the size of its photo. So far it had that of all its sensor data, which many cameras store with a margin that
-- no picture shows. The metadata tells, read as `parse` in `crates/media` does it. An asset goes with the file it shows.
-- Clients hear of both by its new sequence number, and the finder of duplicates, which compares shapes, looks at it again.
CREATE TEMP TABLE resized AS
WITH told AS (
    SELECT r.id, r.asset_id, r.width AS stored_width, r.height AS stored_height,
        '[' || replace(trim(tag.value), ' ', ',') || ']' AS size,
        ifnull(
            r.metadata ->> '$."IFD0:Orientation"',
            (SELECT value FROM json_each(r.metadata) WHERE key LIKE '%:Orientation' LIMIT 1)
        ) IN (5, 6, 7, 8) AS is_turned
    FROM resources r JOIN json_each(r.metadata) tag ON tag.key LIKE '%:DefaultCropSize'
    WHERE r.camera_raw = 1
), sizes AS (
    -- NULL for what is no two numbers, which JSON functions fail on.
    SELECT id, asset_id, stored_width, stored_height, is_turned,
        iif(json_valid(size), iif(json_array_length(size) = 2, size, NULL), NULL) AS size
    FROM told
), photos AS (
    SELECT id, asset_id, stored_width, stored_height,
        iif(is_turned, size ->> 1, size ->> 0) AS width, iif(is_turned, size ->> 0, size ->> 1) AS height
    FROM sizes
), ranked AS (
    SELECT *, row_number() OVER (PARTITION BY id ORDER BY width * height DESC) AS place
    FROM photos
    WHERE typeof(width) = 'integer' AND typeof(height) = 'integer'
        AND width BETWEEN 1 AND stored_width AND height BETWEEN 1 AND stored_height
)
SELECT id, asset_id, width, height FROM ranked
WHERE place = 1 AND (width, height) IS NOT (stored_width, stored_height);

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
