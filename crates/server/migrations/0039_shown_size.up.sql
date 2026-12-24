-- An asset has the size and duration of the file it shows; so far it had those of its primary one, although a phone may
-- have cropped or trimmed what is shown. Clients hear of what changes by its new sequence number, and the finder of
-- duplicates, which compares both, looks at it again.
UPDATE assets SET width = s.width, height = s.height, duration_ms = s.duration_ms, seq = (SELECT value + 1 FROM sequence)
FROM (
    SELECT a.id, r.width, r.height, r.duration_ms, row_number() OVER (
        PARTITION BY a.id
        ORDER BY r.metadata IS NULL,
            CASE
                WHEN a.display = 'raw' AND r.camera_raw = 1 AND r.role IN ('photo', 'alternate_photo') THEN 0
                WHEN r.camera_raw = 0 AND r.kind = a.kind AND r.role IN ('full_size_photo', 'full_size_video') THEN 1
                WHEN r.camera_raw = 0 AND r.kind = a.kind AND r.role IN ('photo', 'video') THEN 2
                WHEN r.id = a.primary_resource_id THEN 3
                ELSE 4
            END,
            r.id DESC
    ) AS place
    FROM assets a JOIN resources r ON r.asset_id = a.id
    WHERE a.primary_resource_id IS NOT NULL
) AS s
WHERE s.id = assets.id AND s.place = 1
    AND (assets.width, assets.height, assets.duration_ms) IS NOT (s.width, s.height, s.duration_ms);
DELETE FROM duplicate_checks WHERE asset_id IN (SELECT id FROM assets WHERE seq > (SELECT value FROM sequence));
UPDATE sequence SET value = value + 1 WHERE EXISTS (SELECT 1 FROM assets WHERE seq > value);
